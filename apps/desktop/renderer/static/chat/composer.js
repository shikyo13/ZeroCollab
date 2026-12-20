/* ZeroCollab chat - Composer: keys, autosize, send, image paste/drop/upload, attachments
 * and per-session drafts.
 * Loaded after chat.js; shares its global state (see index.html script order). */

// --- Input ---

const MENU_STEPS = { ArrowUp: -1, ArrowDown: 1 };

// Keyboard handling shared by the @mention and /command menus. Returns the new highlighted
// index, -1 when Escape closed the menu, or null when the key is not a menu key.
function menuKey(e, menuId, itemSelector, index, pick) {
    const menu = document.getElementById(menuId);
    const items = menu.querySelectorAll(itemSelector);
    const step = MENU_STEPS[e.key];
    if (step) {
        e.preventDefault();
        const next = (index + step + items.length) % items.length;
        items.forEach((el, i) => el.classList.toggle('active', i === next));
        return next;
    }
    if (e.key === 'Tab' || (e.key === 'Enter' && !e.shiftKey)) {
        e.preventDefault();
        pick(items[index]);
        return index;
    }
    if (e.key === 'Escape') {
        menu.classList.add('hidden');
        return -1;
    }
    return null;
}

// Empty composer after a send or a /goal hand-off.
function resetComposerInput(input) {
    input.value = '';
    input.style.height = 'auto';
    window.ReleaseComposing?.changed();
}

function setupInput() {
    const input = document.getElementById('input');

    input.addEventListener('keydown', (e) => {
        if (mentionMenuVisible) {
            const result = menuKey(e, 'mention-menu', '.mention-item', mentionMenuIndex, item => {
                if (item) selectMention(item.dataset.name);
            });
            if (result === -1) mentionMenuVisible = false;
            else if (result !== null) mentionMenuIndex = result;
            if (result !== null) return;
        }
        if (slashMenuVisible) {
            const result = menuKey(e, 'slash-menu', '.slash-item', slashMenuIndex, item => {
                if (item) selectSlashCommand(item.querySelector('.slash-cmd').textContent);
                if (e.key === 'Enter') sendMessage();
            });
            if (result === -1) slashMenuVisible = false;
            else if (result !== null) slashMenuIndex = result;
            if (result !== null) return;
        }
        if (e.key === 'Enter' && !e.shiftKey) {
            e.preventDefault();
            sendMessage();
        }
    });

    // Auto-resize + slash menu + mention menu + send button state
    function onInputChange() {
        restartVoiceAfterEdit();
        input.style.height = 'auto';
        input.style.height = Math.min(input.scrollHeight, CONFIG.composerMaxPx) + 'px';
        updateSlashMenu(input.value);
        updateMentionMenu();
        updateSendButton();
    }
    input.addEventListener('input', onInputChange);
    // Voice typing doesn't always fire 'input' — catch with additional events
    input.addEventListener('compositionend', onInputChange);
    input.addEventListener('change', onInputChange);
    // OS dictation can change the value without firing any event, so poll,
    // but only while the composer has focus (dictation needs focus anyway).
    let _lastInputVal = '';
    let _dictationPoll = null;
    input.addEventListener('focus', () => {
        clearInterval(_dictationPoll);
        _dictationPoll = setInterval(() => {
            if (input.value !== _lastInputVal) {
                _lastInputVal = input.value;
                updateSendButton();
            }
        }, CONFIG.dictationPollMs);
    });
    input.addEventListener('blur', () => { clearInterval(_dictationPoll); _dictationPoll = null; });
    updateSendButton();
}

function updateSendButton() {
    const input = document.getElementById('input');
    const group = document.querySelector('.send-group');
    if (!input) return;
    const hasContent = input.value.trim().length > 0 || pendingAttachments.length > 0;
    const uploading = [...composerUploads.values()].some(job => job.channel === activeChannel && job.state === 'uploading');
    const send = composerSends.get(activeChannel);
    const waiting = send?.state === 'waiting';
    const button = document.getElementById('send');
    button.disabled = uploading || waiting;
    button.textContent = waiting ? 'Sending…' : send?.state === 'uncertain' ? 'Retry previous send' : 'Send';
    document.getElementById('composer-delivery').textContent = send?.notice || '';
    group?.setAttribute('aria-busy', String(uploading || waiting));
    group?.classList.toggle('inactive', !hasContent && send?.state !== 'uncertain');
}

// Keep the submitted payload until the room acknowledges it, including across reconnects.
const composerSends = new Map();

function transmitDraft(send) {
    const channel = send.payload.channel;
    const sent = sendServerEvent(send.payload);
    clearTimeout(send.timer);
    if (sent) {
        send.state = 'waiting';
        send.notice = 'Waiting for the room to accept your message.';
        send.timer = setTimeout(() => markSendUncertain(send), CONFIG.connectionTimeoutMs);
    } else if (send.state !== 'uncertain') {
        send.state = 'offline';
        send.notice = 'Could not send. Your draft is here. Retry when connected.';
    }
    composerSends.set(channel, send);
    updateSendButton();
}

function markSendUncertain(send) {
    if (send.state !== 'waiting') return;
    clearTimeout(send.timer);
    send.state = 'uncertain';
    send.notice = 'Delivery is unconfirmed. Retry the previous send to check it safely.';
    if (activeChannel === send.payload.channel) updateSendButton();
}

Hub.on('chat_connection', ({state}) => {
    if (state !== 'connected') {
        for (const send of composerSends.values()) markSendUncertain(send);
    }
});

Hub.on('message_result', event => {
    const send = [...composerSends.values()].find(item => item.payload?.request_id === event.request_id);
    if (!send) return;
    clearTimeout(send.timer);
    const channel = send.payload.channel;
    const active = channel === activeChannel;
    if (event.status === 'rejected') {
        send.state = 'rejected';
        send.notice = (event.text || 'The room rejected the message.') + ' Your draft is here. Retry when ready.';
    } else if (event.status === 'accepted') {
        const input = document.getElementById('input');
        const draft = active ? {text: input.value, attachments: pendingAttachments, reply: replyingTo} : sessionDrafts.get(channel);
        // Clearing only the unchanged snapshot also protects replies, images and edits in another chat.
        const links = composerLinks.get(channel);
        const matches = draft && draft.text === send.text && draft.reply === send.reply && links === send.links &&
            draft.attachments.length === send.attachments.length &&
            draft.attachments.every((item, i) => item === send.attachments[i]);
        composerSends.delete(channel);
        if (matches) {
            composerLinks.delete(channel);
            sessionDrafts.delete(channel);
            if (active) {
                resetComposerInput(input);
                restartVoiceAfterEdit();
                clearAttachments();
                cancelReply();
            }
        } else {
            composerSends.set(channel, {state: 'edited', notice: 'Previous message accepted. Your edited draft is here.'});
        }
    }
    if (active) updateSendButton();
});

function sendMessage() {
    if (window.chatSessionReadonly?.(activeChannel)) return;
    const previous = composerSends.get(activeChannel);
    if (previous?.state === 'waiting') return;
    if (previous?.state === 'uncertain') {
        transmitDraft(previous);
        return;
    }
    if ([...composerUploads.values()].some(job => job.channel === activeChannel && job.state === 'uploading')) return;
    const input = document.getElementById('input');
    let text = input.value.trim();

    if (document.body.classList.contains('modern-workspace') && /^\/goal(?:\s|$)/i.test(text)) {
        window.dispatchEvent(new CustomEvent('workspace-goal', {detail: text.replace(/^\/goal\s*/i, '')}));
        resetComposerInput(input);
        updateSendButton();
        return;
    }

    if (!text && pendingAttachments.length === 0) return;

    // Prepend active mention toggles if the message doesn't already mention them
    // Skip for non-broadcast slash commands (e.g. /clear, /continue)
    let skipMentions = false;
    if (text.startsWith('/')) {
        const cmdWord = text.split(/\s/)[0].toLowerCase();
        const matchedCmd = SLASH_COMMANDS.find(c => c.cmd.startsWith(cmdWord) || cmdWord.startsWith(c.cmd.split(/\s/)[0]));
        if (matchedCmd && !matchedCmd.broadcast) {
            skipMentions = true;
        }
    }
    if (activeMentions.size > 0 && text && !skipMentions) {
        // activeMentions holds agent ids. Prefix the public handle, and skip agents the
        // text already mentions by id, current handle or any previous handle.
        const lower = text.toLowerCase();
        const mentioned = n => n && new RegExp(`@${n.replace(/[-]/g, '\\-')}(?![\\w-])`).test(lower);
        const missing = [...activeMentions].filter(id => {
            const cfg = window.agentConfig?.[id] || {};
            return ![id, cfg.handle, ...(cfg.previous_handles || [])].some(mentioned);
        });
        if (missing.length > 0) {
            text = missing.map(id => `@${window.agentConfig?.[id]?.handle || id}`).join(' ') + ' ' + text;
        }
    }

    const payload = {
        type: 'message',
        text: text,
        sender: username,
        channel: activeChannel,
        project_id: window.activeProjectId,
        attachments: [...pendingAttachments, ...(composerLinks.get(activeChannel) || []).filter(a => text.includes(a.url))].map(a => ({
            path: a.path,
            name: a.name,
            url: a.url,
            ...(a.kind ? { kind: a.kind, size: a.size, type: a.type } : {}),
            ...(a.id ? { id: a.id, ref: a.ref } : {}),
            ...(a.note ? { note: a.note } : {}),
            ...(a.source ? { source: a.source } : {}),
        })),
    };
    if (replyingTo) {
        payload.reply_to = replyingTo.id;
    }

    const signature = JSON.stringify(payload);
    payload.request_id = previous?.signature === signature ? previous.payload.request_id :
        Array.from(crypto.getRandomValues(new Uint8Array(16)), byte => byte.toString(16).padStart(2, '0')).join('');
    transmitDraft({payload, signature, text: input.value, attachments: [...pendingAttachments], reply: replyingTo,
        links: composerLinks.get(activeChannel)});
    input.focus();
}

// Uploads are scoped to the original draft, including a session switch mid-upload.
const composerUploads = new Map();
const composerLinks = new Map();
let composerUploadId = 0;

function setupPaste() {
    document.getElementById('input').addEventListener('paste', e => {
        const text = e.clipboardData?.getData('text/plain');
        const refs = FileReferences.clipboardEntries(text);
        if (refs) {
            if (window.chatSessionReadonly?.(activeChannel)) return;
            e.preventDefault(); void referenceComposerFiles(refs); return;
        }
        const files = [...(e.clipboardData?.items || [])].filter(item => item.kind === 'file').map(item => item.getAsFile()).filter(Boolean);
        if (!files.length) return; // ordinary text and URL pastes keep their native behavior
        e.preventDefault();
        if (files.every(file => file.type.startsWith('image/'))) void uploadComposerFiles(files);
        else offerComposerFiles(files);
    });
}

function setupDragDrop() {
    const input = document.getElementById('input');
    const footer = input.closest('footer');
    const inChat = target => footer.contains(target) || !!target.closest?.('#timeline');
    const dropzone = document.getElementById('dropzone');
    dropzone.querySelector('.dropzone-inner').textContent = 'Link the original, or choose to upload a copy';
    const hint = footer.querySelector('.input-hint');
    if (hint) hint.textContent = 'Enter to send · Shift+Enter for newline · Paste/drop images, videos or files';
    const picker = document.createElement('input');
    picker.type = 'file'; picker.multiple = true; picker.hidden = true;
    const attach = document.createElement('button');
    attach.id = 'attach-files'; attach.type = 'button'; attach.textContent = '＋';
    attach.title = 'Attach images, videos or files'; attach.setAttribute('aria-label', attach.title);
    attach.addEventListener('click', () => { if (!window.chatSessionReadonly?.(activeChannel)) picker.click(); });
    picker.addEventListener('change', () => { offerComposerFiles([...picker.files]); picker.value = ''; });
    document.getElementById('input-row').insertBefore(attach, input);
    footer.appendChild(picker);
    const status = document.createElement('div');
    status.id = 'composer-uploads'; status.setAttribute('aria-live', 'polite');
    footer.insertBefore(status, document.getElementById('input-row'));
    const choice = document.createElement('div');
    choice.id = 'composer-file-choice'; choice.setAttribute('aria-live', 'polite');
    footer.insertBefore(choice, status);
    const referenceHint = document.createElement('p');
    referenceHint.className = 'composer-reference-hint';
    referenceHint.textContent = 'Paste a file path to reference it without copying.';
    footer.appendChild(referenceHint);
    let dragCount = 0;
    document.addEventListener('dragenter', e => {
        if (!e.dataTransfer?.types?.includes('Files') || window.chatSessionReadonly?.(activeChannel)) return;
        if (!inChat(e.target) && dropzone.classList.contains('hidden')) return;
        e.preventDefault(); dragCount++; dropzone.classList.remove('hidden');
    });
    document.addEventListener('dragleave', e => {
        if (dropzone.classList.contains('hidden')) return;
        if (--dragCount <= 0) { dragCount = 0; dropzone.classList.add('hidden'); }
    });
    document.addEventListener('dragover', e => {
        if (!e.dataTransfer?.types?.includes('Files')) return;
        const handled = e.defaultPrevented;
        e.preventDefault(); // an OS file must never navigate away from the room
        if (!handled)
            e.dataTransfer.dropEffect = !dropzone.classList.contains('hidden') || inChat(e.target) ? 'copy' : 'none';
    });
    document.addEventListener('drop', e => {
        const inComposer = inChat(e.target) || !dropzone.classList.contains('hidden');
        dragCount = 0; dropzone.classList.add('hidden');
        if (e.defaultPrevented) return; // e.g. Board gallery owns this drop
        if (e.dataTransfer?.types?.includes('Files')) e.preventDefault();
        if (!inComposer || !e.dataTransfer?.files?.length) return;
        e.preventDefault(); offerComposerFiles([...e.dataTransfer.files]);
    });
    window.addEventListener('blur', () => { dragCount = 0; dropzone.classList.add('hidden'); });
}

function offerComposerFiles(files) {
    if (window.chatSessionReadonly?.(activeChannel)) return;
    const channel = activeChannel;
    const paths = files.map(file => {
        try { return window.ZeroCollabDesktop?.pathForFile?.(file) || ''; }
        catch { return ''; }
    });
    if (paths.length && paths.every(path => FileReferences.isReferencePath(path))) {
        void referenceComposerFiles(paths.map(reference => ({ reference, fallback: reference + '\n' })));
        return;
    }
    FileReferences.offerFiles(channel, files, uploadComposerFiles, repositionScrollAnchor, async () => {
        let text;
        try { text = await navigator.clipboard.readText(); }
        catch { throw new Error('Clipboard unavailable. Copy the path in Explorer with Ctrl+Shift+C, then paste here with Ctrl+V.'); }
        if (channel !== activeChannel) throw new Error('The chat changed. Paste the path in the intended chat.');
        const refs = FileReferences.clipboardEntries(text);
        if (!refs) throw new Error('Copy the path first: in Explorer select it and press Ctrl+Shift+C.');
        await referenceComposerFiles(refs);
    });
}

function renderComposerUploads() {
    queueMicrotask(() => window.ReleaseComposing?.changed());
    const status = document.getElementById('composer-uploads');
    if (!status) return;
    status.replaceChildren();
    FileReferences.renderChoice(activeChannel, uploadComposerFiles, repositionScrollAnchor);
    for (const [id, job] of composerUploads) {
        if (job.channel !== activeChannel) continue;
        const chip = document.createElement('span');
        chip.className = 'composer-upload ' + job.state;
        chip.textContent = job.state === 'error' ? `${job.name}: ${job.error}` : `${job.operation || 'Uploading'} ${job.name} · ${job.progress}`;
        if (job.state === 'error') {
            const dismiss = document.createElement('button');
            dismiss.type = 'button'; dismiss.textContent = '×'; dismiss.setAttribute('aria-label', `Dismiss upload error for ${job.name}`);
            dismiss.onclick = () => { composerUploads.delete(id); renderComposerUploads(); };
            if (job.reference) {
                const retry = document.createElement('button');
                retry.type = 'button'; retry.textContent = 'Retry path';
                retry.addEventListener('click', () => { composerUploads.delete(id); void referenceComposerFiles([job.reference]); });
                chip.appendChild(retry);
            }
            chip.appendChild(dismiss);
        }
        status.appendChild(chip);
    }
    updateSendButton(); repositionScrollAnchor();
}

function requestComposerUpload(file, job) {
    return new Promise((resolve, reject) => {
        const xhr = new XMLHttpRequest();
        xhr.open('POST', '/api/upload');
        if (SESSION_TOKEN) xhr.setRequestHeader('X-Session-Token', SESSION_TOKEN);
        xhr.timeout = 10 * 60 * 1000;
        xhr.upload.onprogress = e => {
            job.progress = e.lengthComputable ? Math.round(e.loaded * 100 / e.total) + '%' : 'uploading';
            renderComposerUploads();
        };
        xhr.onload = () => {
            let data;
            try { data = JSON.parse(xhr.responseText); } catch { reject(new Error('The upload server returned an unreadable response')); return; }
            if (xhr.status < 200 || xhr.status >= 300 || !/^\/uploads\/[a-z0-9_-][a-z0-9_.-]*$/i.test(data.url || '')) {
                reject(new Error(data.error || `Upload failed (${xhr.status})`)); return;
            }
            resolve(data);
        };
        xhr.onerror = () => reject(new Error('Upload connection lost. Try attaching the file again.'));
        xhr.ontimeout = () => reject(new Error('Upload timed out. Try attaching the file again.'));
        const form = new FormData(); form.append('file', file); xhr.send(form);
    });
}

// Rebase the captured insertion point when the user types while an upload runs.
function uploadAnchorPosition(anchor, text) {
    const old = anchor.text;
    let prefix = 0, suffix = 0;
    while (prefix < old.length && prefix < text.length && old[prefix] === text[prefix]) prefix++;
    while (suffix < old.length - prefix && suffix < text.length - prefix && old[old.length - 1 - suffix] === text[text.length - 1 - suffix]) suffix++;
    if (anchor.position <= prefix) return anchor.position;
    if (anchor.position >= old.length - suffix) return anchor.position + text.length - old.length;
    return prefix + text.length - prefix - suffix;
}

function insertComposerText(insertion, channel, anchor) {
    const input = document.getElementById('input');
    const draft = channel === activeChannel ? null : (sessionDrafts.get(channel) || { text: '', attachments: [] });
    const text = draft ? draft.text : input.value;
    const pos = Math.max(0, Math.min(text.length, uploadAnchorPosition(anchor, text)));
    const next = text.slice(0, pos) + insertion + text.slice(pos);
    anchor.text = next; anchor.position = pos + insertion.length;
    if (draft) { draft.text = next; sessionDrafts.set(channel, draft); }
    else { input.value = next; input.setSelectionRange(anchor.position, anchor.position); input.dispatchEvent(new Event('input', { bubbles: true })); }
    window.ReleaseComposing?.changed();
}

function insertComposerAttachment(attachment, channel, anchor) {
    const input = document.getElementById('input');
    if (attachment.kind === 'image') {
        if (channel === activeChannel) { pendingAttachments.push(attachment); renderAttachments(); }
        else {
            const draft = sessionDrafts.get(channel) || { text: '', attachments: [] };
            draft.attachments.push(attachment); sessionDrafts.set(channel, draft);
        }
        return;
    }
    const draft = channel === activeChannel ? null : (sessionDrafts.get(channel) || { text: '', attachments: [] });
    const text = draft ? draft.text : input.value;
    const pos = Math.max(0, Math.min(text.length, uploadAnchorPosition(anchor, text)));
    const label = attachment.name.replace(/[\[\]\\\r\n]/g, ' ');
    const link = `[${label}](${attachment.url})`;
    const insertion = (pos && !/\s/.test(text[pos - 1]) ? '\n' : '') + link + '\n';
    insertComposerText(insertion, channel, anchor);
    composerLinks.set(channel, [...(composerLinks.get(channel) || []), attachment]);
    window.ReleaseComposing?.changed();
}

async function transferComposerFiles(items, operation, request) {
    if (!items.length || window.chatSessionReadonly?.(activeChannel)) return;
    const channel = activeChannel;
    const input = document.getElementById('input');
    const anchor = { text: input.value, position: input.selectionStart ?? input.value.length };
    const jobs = items.map(item => {
        const id = ++composerUploadId;
        const job = { channel, name: item.name, reference: item.reference, operation, state: 'uploading', progress: '0%' };
        composerUploads.set(id, job); return { id, job, item };
    });
    renderComposerUploads();
    for (const { id, job, item } of jobs) {
        try {
            const data = await request(item, job);
            insertComposerAttachment(data, channel, anchor);
            composerUploads.delete(id);
            if (item.reference) FileReferences.clearChoice(channel, uploadComposerFiles, repositionScrollAnchor);
        } catch (error) {
            job.state = 'error'; job.error = error.message || `${operation} failed`;
            if (item.fallback) {
                insertComposerText(item.fallback, channel, anchor);
                job.error += ' Kept as text in your draft.';
            }
        }
        renderComposerUploads();
    }
}

async function uploadComposerFiles(files) {
    await transferComposerFiles(files.map(file => ({ name: file.name || 'Pasted image', file })), 'Uploading',
        async (item, job) => {
            const data = await requestComposerUpload(item.file, job);
            return { name: data.name || item.name, url: data.url,
                kind: data.kind || (item.file.type.startsWith('image/') ? 'image' : 'file'),
                size: data.size ?? item.file.size, type: data.type || item.file.type };
        });
}

async function referenceComposerFiles(refs) {
    await transferComposerFiles(refs.map(ref => {
        const item = typeof ref === 'string' ? { reference: ref } : ref;
        return { ...item, name: item.reference };
    }), 'Referencing',
        item => FileReferences.register(item.reference));
}

// Kept for existing image callers, using the same accepted/error path.
async function uploadImage(file) { await uploadComposerFiles(file ? [file] : []); }

function renderAttachments() {
    queueMicrotask(() => window.ReleaseComposing?.changed());
    const container = document.getElementById('attachments');
    container.innerHTML = '';

    pendingAttachments.forEach((att, i) => {
        const wrap = document.createElement('div');
        wrap.className = 'attachment-preview';
        wrap.innerHTML = `
            <img src="${escapeHtml(FileReferences.authenticatedURL(att.url) || att.url)}" alt="${escapeHtml(att.name)}" data-note="${escapeHtml(att.note || '')}" data-source="${escapeHtml(att.source || '')}" data-url="${escapeHtml(att.url)}" onclick="openImageModal(this.dataset.url)" title="Click to preview">
            <button class="remove-btn" onclick="removeAttachment(${i})">x</button>
        `;
        container.appendChild(wrap);
    });
    repositionScrollAnchor();
}

function removeAttachment(index) {
    pendingAttachments.splice(index, 1);
    renderAttachments();
}

function clearAttachments() {
    queueMicrotask(() => window.ReleaseComposing?.changed());
    pendingAttachments = [];
    document.getElementById('attachments').innerHTML = '';
    repositionScrollAnchor();
}

// Keep unsent content scoped to a stable session ID, including project switches.
const sessionDrafts = new Map();
window._onSessionDraftSwitch = function(previous, next) {
    const input = document.getElementById('input');
    if (!input) return;
    sessionDrafts.set(previous, { text: input.value, attachments: [...pendingAttachments], reply: replyingTo });
    exitDeleteMode();
    cancelReply();
    const draft = sessionDrafts.get(next);
    replyingTo = draft?.reply || null;
    renderReplyPreview();
    input.value = draft?.text || '';
    pendingAttachments = draft?.attachments ? [...draft.attachments] : [];
    renderAttachments();
    queueMicrotask(() => { if (activeChannel === next) renderComposerUploads(); });
    input.dispatchEvent(new Event('input', { bubbles: true }));
};

// Boolean snapshot includes retained inactive chats and unfinished file choices.
window.ReleaseComposing?.register(() => {
    if (document.getElementById('input')?.value.length || pendingAttachments.length || composerUploads.size || FileReferences.hasPendingChoice()) return true;
    for (const [channel, draft] of sessionDrafts) {
        if (channel !== activeChannel && (draft.text.length || draft.attachments.length)) return true;
    }
    return false;
});
