// Exercise the shipped composer without a desktop. Only the socket and view elements are fixtures.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const {webcrypto} = require('node:crypto');

const root = path.resolve(__dirname, '../apps/desktop/renderer/static');
const elements = Object.fromEntries(['input', 'send', 'composer-delivery', 'attachments'].map(id => [id, {
    value: '', style: {}, focus() {}, dispatchEvent() {}, appendChild() {},
}]));
const channel = 'first';
const sent = [];
let online = false;
const context = vm.createContext({
    document: {
        getElementById: id => elements[id],
        createElement: () => ({}),
        querySelector: () => null,
        body: {classList: {contains: () => false}},
    },
    crypto: webcrypto, setTimeout, clearTimeout, queueMicrotask() {}, Event,
    CONFIG: {connectionTimeoutMs: 60000, replyPreviewChars: 60},
    activeChannel: channel, activeProjectId: 'fixture', username: 'user',
    pendingAttachments: [{url: '/uploads/image.png', name: 'image.png'}],
    replyingTo: {id: 12, sender: 'other', text: 'previous', mention: ''},
    activeMentions: new Set(), SLASH_COMMANDS: [],
    sendServerEvent(payload) {
        if (online) sent.push(JSON.parse(JSON.stringify(payload)));
        return online;
    },
    restartVoiceAfterEdit() {}, repositionScrollAnchor() {}, exitDeleteMode() {},
    renderReplyPreview() {}, cancelReply() { context.replyingTo = null; },
    escapeHtml: String, FileReferences: {authenticatedURL: value => value},
});
context.window = context;
const run = source => vm.runInContext(source, context);
for (const file of ['core.js', 'chat/composer.js']) run(fs.readFileSync(path.join(root, file), 'utf8'));
const submit = () => run('sendMessage()');
function result(request, status) {
    context.Hub.emit('message_result', {request_id: request.request_id, status, text: 'Read-only chat.'});
}
function switchTo(next) {
    context._onSessionDraftSwitch(context.activeChannel, next);
    context.activeChannel = next;
    run('updateSendButton()');
}

elements.input.value = 'first draft';
submit();
assert.equal(sent.length, 0);
assert.equal(elements.input.value, 'first draft');
assert.equal(context.pendingAttachments.length, 1);
assert.equal(context.replyingTo.id, 12);
assert.match(elements['composer-delivery'].textContent, /Retry/);

online = true;
submit(); submit();
assert.equal(sent.length, 1);
assert.equal(sent[0].attachments.length, 1);
assert.equal(sent[0].reply_to, 12);
assert.equal(elements.input.value, 'first draft');
result(sent[0], 'rejected');
assert.equal(elements.input.value, 'first draft');
assert.equal(context.pendingAttachments.length, 1);
assert.equal(context.replyingTo.id, 12);
assert.match(elements['composer-delivery'].textContent, /Read-only/);

submit();
context.Hub.emit('chat_connection', {state: 'reconnecting'});
elements.input.value = 'newer text';
submit();
assert.equal(sent.length, 3);
assert.deepEqual(sent[1], sent[2]); // Ambiguous retry resubmits the original bytes and ID.
result(sent[2], 'accepted');
assert.equal(elements.input.value, 'newer text');
assert.equal(context.pendingAttachments.length, 1);
assert.equal(context.replyingTo.id, 12);

submit();
switchTo('second');
elements.input.value = 'separate draft';
result(sent.at(-1), 'accepted');
assert.equal(elements.input.value, 'separate draft');
switchTo('first');
assert.equal(elements.input.value, '');
assert.equal(context.pendingAttachments.length, 0);
assert.equal(context.replyingTo, null);
switchTo('second');
assert.equal(elements.input.value, 'separate draft');
console.log('Composer kept offline, rejected, edited and cross-channel drafts and reused the original send on retry.');

