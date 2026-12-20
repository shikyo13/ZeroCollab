"""JSONL message persistence for the chat room with observer callbacks."""

from bisect import bisect_left, bisect_right
from contextlib import contextmanager
from itertools import islice
from operator import itemgetter
import json
import os
import time
import threading
import uuid
from pathlib import Path

from zerocollab.storage.durable import atomic_write


_message_id = itemgetter("id")


class MessageStore:
    def __init__(self, path: str):
        self._path = Path(path)
        self._path.parent.mkdir(parents=True, exist_ok=True)
        self._messages: list[dict] = []
        self._accepted_requests: set[str] = set()
        self._next_id: int = 0  # monotonically increasing, survives deletions
        self._lock = threading.RLock()
        self._callbacks: list = []  # called on each new message
        self._delete_callbacks: list = []  # called on message deletion
        self.upload_dir = self._path.parent.parent / "uploads"  # Default fallback
        self._ordered_ids = True
        self._load()
        counter = self._path.with_suffix(self._path.suffix + ".next-id")
        if counter.exists():
            self._next_id = max(self._next_id, int(counter.read_text(encoding="utf-8")))

    def _load(self):
        if not self._path.exists():
            return
        max_id = -1
        with open(self._path, "r", encoding="utf-8") as f:
            for i, line in enumerate(f):
                line = line.strip()
                if not line:
                    continue
                try:
                    msg = json.loads(line)
                    if "_accepted_request" in msg:
                        self._accepted_requests.add(msg["_accepted_request"])
                        continue
                    if msg.get("client_request"):
                        self._accepted_requests.add(msg["client_request"])
                    # Preserve persisted ID; fall back to line number for legacy data
                    if "id" not in msg:
                        msg["id"] = i
                    # Historic imports may have duplicate or out-of-order IDs. Preserve
                    # their file order and use the original scan in that case.
                    if msg["id"] <= max_id:
                        self._ordered_ids = False
                    if msg["id"] > max_id:
                        max_id = msg["id"]
                    self._messages.append(msg)
                except json.JSONDecodeError:
                    continue
        self._next_id = max_id + 1

    def on_message(self, callback):
        """Register a callback(msg) called whenever a message is added."""
        self._callbacks.append(callback)

    def accepted_request(self, key: str) -> bool:
        with self._lock:
            return key in self._accepted_requests

    def add(self, sender: str, text: str, msg_type: str = "chat",
            attachments: list | None = None, reply_to: int | None = None,
            channel: str = "general",
            metadata: dict | None = None,
            uid: str | None = None,
            timestamp: float | None = None,
            time_str: str | None = None,
            _bulk: bool = False, client_request: str | None = None) -> dict | None:
        with self._lock:
            if client_request and client_request in self._accepted_requests:
                return None
            ts = timestamp if timestamp is not None else time.time()
            msg = {
                "id": self._next_id,
                "uid": uid or str(uuid.uuid4()),
                "sender": sender,
                "text": text,
                "type": msg_type,
                "timestamp": ts,
                "time": time_str or time.strftime("%H:%M:%S"),
                "attachments": attachments or [],
                "channel": channel,
            }
            if reply_to is not None:
                msg["reply_to"] = reply_to
            if metadata:
                msg["metadata"] = metadata
            if client_request:
                msg["client_request"] = client_request
            self._next_id += 1
            if not _bulk:
                with open(self._path, "a", encoding="utf-8") as f:
                    start = f.tell()
                    try:
                        f.write(json.dumps(msg, ensure_ascii=False) + "\n")
                        f.flush()
                        os.fsync(f.fileno())
                    except OSError:
                        # A failed flush can leave a complete line on disk while the
                        # caller still owns its draft. Undo that append before retry.
                        f.seek(start)
                        f.truncate()
                        raise
            if self._messages and self._messages[-1]["id"] >= msg["id"]:
                self._ordered_ids = False
            self._messages.append(msg)
            if client_request:
                self._accepted_requests.add(client_request)

        # Fire callbacks outside the lock (skip during bulk import)
        if not _bulk:
            for cb in self._callbacks:
                try:
                    cb(msg)
                except Exception:
                    pass

        return msg

    @contextmanager
    def import_batch(self):
        """Stage bulk additions under the store lock; publish only after persistence.

        Published message dicts must not be mutated. The reentrant lock allows
        add(_bulk=True) to reuse normal record construction inside this scope.
        """
        with self._lock:
            previous = self._messages
            self._messages = list(previous)
            try:
                yield
                if self._messages != previous:
                    self._rewrite()
            except BaseException:
                self._messages = previous
                # Allocated IDs may be skipped, never reused after a failed write.
                raise

    def resolve_import_replies(self, pending):
        """Resolve staged reply UIDs without mutating previously published dicts."""
        with self._lock:
            uid_to_id = {m['uid']: m['id'] for m in self._messages if m.get('uid')}
            targets = {local_id: uid_to_id[uid] for local_id, uid in pending if uid in uid_to_id}
            self._messages = [{**m, 'reply_to': targets[m['id']]} if m['id'] in targets else m
                              for m in self._messages]

    def flush_bulk(self):
        """Write all in-memory messages to disk. Call after bulk add operations."""
        with self._lock:
            self._rewrite()

    def update_reply_to(self, msg_id: int, reply_to: int):
        """Set reply_to on an existing message (used by import to rebuild links)."""
        self.update_message(msg_id, {"reply_to": reply_to})

    def _rewrite(self, messages=None, clear_request=None):
        """Commit a replacement log, then publish its in-memory view.

        Persist the high-water mark first: if log replacement fails, skipping
        IDs is safe; reusing IDs referenced by saved cursors is not.
        Caller holds _lock. Bulk imports may already have staged memory edits.
        """
        candidate = self._messages if messages is None else messages
        counter = self._path.with_suffix(self._path.suffix + ".next-id")
        atomic_write(counter, lambda stream: stream.write(str(self._next_id)))

        def write_messages(stream):
            remaining_requests = self._accepted_requests.copy()
            if clear_request:
                remaining_requests.add(clear_request)
            for message in candidate:
                remaining_requests.discard(message.get("client_request"))
                stream.write(json.dumps(message, ensure_ascii=False) + "\n")
            # A retry after a delete or /clear must not resurrect the message or clear
            # later additions. Keep these private receipts in the same atomic commit.
            for request in remaining_requests:
                stream.write(json.dumps({"_accepted_request": request}) + "\n")

        atomic_write(self._path, write_messages)
        self._messages = candidate
        # Rewrites can include imports or edits to identifiers. Check only after
        # the write succeeds, under the same lock that publishes the new list.
        self._ordered_ids = all(candidate[i - 1]["id"] < candidate[i]["id"]
                                for i in range(1, len(candidate)))
        if clear_request:
            self._accepted_requests.add(clear_request)

    def get_by_id(self, msg_id: int) -> dict | None:
        with self._lock:
            messages = self._messages
            if not self._ordered_ids or not isinstance(msg_id, int):
                return next((m for m in messages if m["id"] == msg_id), None)
            i = bisect_left(messages, msg_id, key=_message_id)
            return messages[i] if i < len(messages) and messages[i]["id"] == msg_id else None

    def get_recent(self, count: int = 50, channel: str | None = None) -> list[dict]:
        with self._lock:
            if not channel:
                return self._messages[-count:]
            if count <= 0:  # Keep the original slice semantics for older callers.
                return [m for m in self._messages if m.get("channel", "general") == channel][-count:]
            recent = (m for m in reversed(self._messages) if m.get("channel", "general") == channel)
            result = list(islice(recent, count))
            result.reverse()
            return result

    def get_since(self, since_id: int = 0, channel: str | None = None) -> list[dict]:
        with self._lock:
            messages = self._messages
            if self._ordered_ids:
                start = bisect_right(messages, since_id, key=_message_id)
                if not channel:
                    return messages[start:]
                return [messages[i] for i in range(start, len(messages))
                        if messages[i].get("channel", "general") == channel]
            return [m for m in messages if m["id"] > since_id
                    and (not channel or m.get("channel", "general") == channel)]

    def chat_page(self, count, channel=None, after=None, allowed=None):
        """First look/resync returns the tail. An incremental cursor returns its oldest unseen page."""
        if count < 1:
            raise ValueError("Message count must be positive")
        with self._lock:
            rows = self._messages
            if after is None:
                indices = range(len(rows) - 1, -1, -1)
            elif self._ordered_ids:
                indices = range(bisect_right(rows, after, key=_message_id), len(rows))
            else:
                indices = sorted((i for i, row in enumerate(rows) if row["id"] > after),
                                 key=lambda i: rows[i]["id"])
            page, visible = [], {}
            for i in indices:
                row = rows[i]
                name = row.get("channel", "general")
                if channel and channel != name:
                    continue
                if allowed:
                    if name not in visible:
                        visible[name] = allowed(name)
                    if not visible[name]:
                        continue
                page.append(row)
                if len(page) == count:
                    break
            if after is None:
                page.reverse()
            return page

    def search(self, query: str, channel_allowed=None, limit: int = 20) -> list[dict]:
        """Newest first: messages whose text or an attachment's name contains query, ignoring case. All messages
        are already in memory, so a scan is enough (about 20k messages in tens of milliseconds); limit stops it."""
        needle = query.casefold()
        found = []
        with self._lock:
            for message in reversed(self._messages):
                if channel_allowed is not None and not channel_allowed(message.get("channel", "general")):
                    continue
                names = [a.get("name") or "" for a in message.get("attachments") or [] if isinstance(a, dict)]
                if needle in (message.get("text") or "").casefold() or any(needle in n.casefold() for n in names):
                    found.append(message)
                    if len(found) >= limit:
                        break
        return found

    def delete(self, msg_ids: list[int]) -> list[int]:
        """Delete messages, retaining uploads shared by chat and board records."""
        with self._lock:
            existing = {m["id"] for m in self._messages}
            deleted = list(dict.fromkeys(mid for mid in msg_ids if mid in existing))
            if deleted:
                removed = set(deleted)
                self._rewrite([m for m in self._messages if m["id"] not in removed])

        # Upload lifetime is independent of a message: task evidence and other
        # messages can retain the same URL. Physical cleanup needs all references.
        for cb in self._delete_callbacks:
            try:
                cb(deleted)
            except Exception:
                pass
        return deleted

    def on_delete(self, callback):
        """Register a callback(ids) called when messages are deleted."""
        self._delete_callbacks.append(callback)

    def update_message(self, msg_id: int, updates: dict) -> dict | None:
        """Commit updated fields and return the updated message, or None."""
        with self._lock:
            for i, message in enumerate(self._messages):
                if message["id"] == msg_id:
                    updated = {**message, **updates}
                    candidate = list(self._messages)
                    candidate[i] = updated
                    self._rewrite(candidate)
                    return dict(updated)
            return None

    def clear(self, channel: str | None = None, client_request: str | None = None):
        """Clear all messages, or only messages in the specified channel."""
        with self._lock:
            if client_request and client_request in self._accepted_requests:
                return False
            candidate = [m for m in self._messages
                         if channel and m.get("channel", "general") != channel]
            self._rewrite(candidate, clear_request=client_request)
            return True

    def rename_channel(self, old_name: str, new_name: str):
        """Migrate all messages from old_name to new_name."""
        with self._lock:
            if any(m.get("channel") == old_name for m in self._messages):
                self._rewrite([{**m, "channel": new_name} if m.get("channel") == old_name
                               else m for m in self._messages])

    def rename_sender(self, old_name: str, new_name: str) -> int:
        """Rename sender on all matching messages. Returns count updated."""
        with self._lock:
            count = sum(m.get("sender") == old_name for m in self._messages)
            if count:
                self._rewrite([{**m, "sender": new_name} if m.get("sender") == old_name
                               else m for m in self._messages])
        return count

    def delete_channel(self, name: str):
        """Remove all messages belonging to a deleted channel."""
        with self._lock:
            candidate = [m for m in self._messages if m.get("channel") != name]
            if len(candidate) != len(self._messages):
                self._rewrite(candidate)

    @property
    def last_id(self) -> int:
        with self._lock:
            return self._messages[-1]["id"] if self._messages else -1
