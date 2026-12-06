const entries = __ENTRIES__;
const module = Process.getModuleByName('SimCity.exe');
const hooks = [];
let total = 0;
let stopped = false;
function finish(kind) {
    if (stopped) return;
    stopped = true;
    for (const hook of hooks) hook.detach();
    send({kind});
}
for (const [direction, entry] of Object.entries(entries)) {
    hooks.push(Interceptor.attach(module.base.add(entry.rva), {
        onEnter() {
            this.socket = this.context.ecx;
            this.buffer = this.context.esp.add(4).readPointer();
            this.capacity = this.context.esp.add(8).readS32();
        },
        onLeave(value) {
            if (stopped) return;
            const size = value.toInt32();
            if (size <= 0) return;
            if (size > this.capacity || size > 65536 || this.buffer.isNull()) {
                finish('agent_read_error');
                return;
            }
            total += size;
            if (total > 32 * 1024 * 1024) { finish('limit'); return; }
            try {
                send({kind:'data', direction, socket:this.socket.toString()}, this.buffer.readByteArray(size));
            } catch (_) { finish('agent_read_error'); }
        }
    }));
}
setTimeout(() => finish('stopped'), __DURATION__);
