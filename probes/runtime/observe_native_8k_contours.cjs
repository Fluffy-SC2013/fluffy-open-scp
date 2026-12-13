'use strict';

// Classify executable instructions even if the driver drops CTAB and DBUG.
// Fingerprints of executable words only, common to all four retail tiers.
function roadPass(words) {
    let i = 1;
    while ((words[i] & 65535) === 65534) i += 1 + (words[i] >>> 16);
    if (words[words.length - 1] !== 65535) return null;
    const count = words.length - i;
    if (![30, 143, 133, 181, 46].includes(count)) return null;
    let hash = 2166136261;
    for (; i < words.length; i++) hash = Math.imul(hash ^ words[i], 16777619) >>> 0;
    switch (hash) {
        case 0x4b06b3a6: return 'height-copy-stock';
        case 0x2f8f6e3d: return 'height-copy-4tap';
        case 0x5d840ef4: case 0xc7ee48f3: case 0x4e2e6ccd: case 0x463ce2b7:
            return 'road-mask-' + hash.toString(16);
        default: return null;
    }
}

function classify(words) {
    let uv = false, clip = false, patched = false;
    if (words[0] !== 0xffff0300) return null;
    const road = roadPass(words);
    if (road) return road;
    for (let i = 1; i < words.length;) {
        const op = words[i];
        if (op === 65535) return uv && clip ? (patched ? 'r1' : 'stock') : null;
        if ((op & 65535) === 65534) {
            i += 1 + (op >>> 16);
            continue;
        }
        const match = (...tokens) => tokens.every((t, j) => words[i + j] === t);
        if (match(0x05000051, 0xa00f00df, 0x43000000, 0x3f000000, 0xc2810000, 0x41000000)) patched = true;
        if (patched) {
            uv ||= match(0x04000004, 0x80230000, 0x90ee0000, 0xa00000df, 0x80e4001f);
            clip ||= match(0x04000004, 0x80230000, 0x80e4001f, 0xa1ff00df, 0x9be40001);
        } else {
            uv ||= match(0x04000004, 0x80230000, 0x90ee0000, 0xa0e4000a, 0x80550000);
            clip ||= match(0x03000002, 0x80230000) && words[i + 3] === 0x9be40001;
        }
        i += 1 + ((op >>> 24) & 15);
    }
    return null;
}

function observe() {
    const seen = new Set();
    const slot = (obj, index) => obj.readPointer().add(index * Process.pointerSize).readPointer();
    function hook(address, callbacks) {
        if (seen.has(String(address))) return;
        Interceptor.attach(address, callbacks);
        seen.add(String(address));
    }
    const method = (obj, index, ...args) =>
        new NativeFunction(slot(obj, index), 'int', ['pointer', ...args], 'stdcall');
    const shaders = new Map();
    const active = new Map();
    const reported = new Set();
    function sample(device, variant) {
        const road = variant.startsWith('road-') || variant.startsWith('height-');
        const sampler = road ? 14 : 6;
        const constants = Memory.alloc(16);
        const texture = Memory.alloc(Process.pointerSize);
        const desc = Memory.alloc(32);
        const hr = method(device, 110, 'uint', 'pointer', 'uint')(device, road ? 0 : 10, constants, 1);
        const c10 = hr < 0 ? null : Array.from(new Float32Array(constants.readByteArray(16)));
        let size = null;
        if (method(device, 64, 'uint', 'pointer')(device, sampler, texture) >= 0) {
            const tex = texture.readPointer();
            if (!tex.isNull()) {
                try {
                    if (method(tex, 10)(tex) === 3 &&
                        method(tex, 17, 'uint', 'pointer')(tex, 0, desc) >= 0) {
                        size = [desc.add(24).readU32(), desc.add(28).readU32()];
                    }
                } finally { method(tex, 2)(tex); }
            }
        }
        const event = {event: 'draw', variant, size};
        if (road) {
            if (variant.startsWith('road-')) event.c0 = c10;
            const state = Memory.alloc(4);
            const getState = method(device, 68, 'uint', 'uint', 'pointer');
            event.s14Filters = [5, 6, 7].map(key =>
                getState(device, sampler, key, state) < 0 ? null : state.readU32());
        } else event.c10 = c10;
        const key = JSON.stringify(event);
        if (!reported.has(key)) {
            reported.add(key);
            send(event);
        }
    }
    function lookup(shader) {
        if (shader.isNull()) return null;
        const id = String(shader);
        if (!shaders.has(id)) {
            const get = method(shader, 4, 'pointer', 'pointer');
            const len = Memory.alloc(4);
            if (get(shader, ptr(0), len) < 0) return null;
            const n = len.readU32();
            if (n > 262144 || n % 4) return null;
            const data = Memory.alloc(n);
            if (get(shader, data, len) < 0) return null;
            const variant = classify(new Uint32Array(data.readByteArray(n)));
            shaders.set(id, variant);
            if (variant) send({event: 'existing', variant, id});
        }
        return shaders.get(id);
    }
    function deviceReady(device) {
        send({event: 'device'});
        hook(slot(device, 106), {
            onEnter(args) {
                this.out = args[2];
                this.code = args[1];
            },
            onLeave(hr) {
                if (hr.toInt32() < 0) return;
                const id = String(this.out.readPointer());
                shaders.delete(id);
                const code = this.code;
                if (code.readU32() !== 0xffff0300) return;
                for (let i = 1; i < 65536;) {
                    const op = code.add(i * 4).readU32();
                    if (op === 65535) {
                        const variant = classify(new Uint32Array(code.readByteArray((i + 1) * 4)));
                        if (variant) {
                            shaders.set(id, variant);
                            send({event: 'created', variant, id});
                        }
                        return;
                    }
                    i += 1 + ((op & 65535) === 65534 ? op >>> 16 : (op >>> 24) & 15);
                }
            }
        });
        hook(slot(device, 107), {onEnter(args) {
            active.set(String(args[0]), lookup(args[1]));
        }});
        for (const index of [81, 82, 83, 84]) {
            hook(slot(device, index), {onEnter(args) {
                const id = String(args[0]);
                const variant = active.get(id);
                if (!variant) return;
                active.delete(id);
                sample(args[0], variant);
            }});
        }
    }
    function factory(obj, ex) {
        if (obj.isNull()) return;
        for (const index of ex ? [16, 20] : [16]) {
            hook(slot(obj, index), {
                onEnter(args) { this.out = args[index === 16 ? 6 : 7]; },
                onLeave(hr) { if (hr.toInt32() >= 0) deviceReady(this.out.readPointer()); }
            });
        }
    }
    // A late attach missed the factory. Obtain method addresses from a separate
    // windowed device, release it immediately and never reset the game's device.
    function late(m) {
        const create = new NativeFunction(m.getExportByName('Direct3DCreate9'),
            'pointer', ['uint'], 'stdcall');
        const window = new NativeFunction(Process.getModuleByName('user32.dll')
            .getExportByName('GetDesktopWindow'), 'pointer', [], 'stdcall')();
        const obj = create(32);
        if (obj.isNull()) throw Error('D3D9 factory unavailable');
        try {
            const pp = Memory.alloc(56);
            pp.writeU32(1);
            pp.add(4).writeU32(1);
            pp.add(24).writeU32(1);
            pp.add(28).writePointer(window);
            pp.add(32).writeU32(1);
            const out = Memory.alloc(4);
            const hr = method(obj, 16, 'uint', 'uint', 'pointer', 'uint', 'pointer', 'pointer')
                (obj, 0, 1, window, 0x44, pp, out);
            if (hr < 0) throw Error('D3D9 method lookup failed: ' + hr);
            const device = out.readPointer();
            try { deviceReady(device); } finally { method(device, 2)(device); }
        } finally { method(obj, 2)(obj); }
    }
    const loaded = new Set(Process.enumerateModules().map(m => m.path));
    return Process.attachModuleObserver({onAdded(m) {
        if (!/\\(syswow64|system32)\\d3d9\.dll$/i.test(m.path)) return;
        send({event: 'd3d9', path: m.path});
        if (loaded.has(m.path) && Process.pointerSize === 4) setImmediate(() => late(m));
        hook(m.getExportByName('Direct3DCreate9'), {onLeave(obj) { factory(obj, false); }});
        const ex = m.findExportByName('Direct3DCreate9Ex');
        if (ex) hook(ex, {
            onEnter(args) { this.out = args[1]; },
            onLeave(hr) { if (hr.toInt32() >= 0) factory(this.out.readPointer(), true); }
        });
    }});
}
if (typeof module !== 'undefined') module.exports = classify;
else globalThis.observer = observe();
