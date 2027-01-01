/* ES5, one instance per UI owner. Explicit inputs only. Never queue input or commands. */
var ScpSchedule = (function () {
    "use strict";
    function Island() {
        this.cells = [];
        this.queue = [];
        this.hidden = false;
        this.writing = false;
        this.dead = false;
        this.generation = 1;
    }
    Island.prototype.bind = function (target, apply, read) {
        if (this.dead) throw Error("disposed");
        return this.cells.push({node:target, apply:apply, read:read, pending:false,
            value:void 0, last:void 0, ready:false}) - 1;
    };
    // Slots are assigned once when a layout is mounted. First write determines order.
    Island.prototype.set = function (id, value, generation) {
        if (this.dead || generation !== void 0 && generation !== this.generation) return;
        var c = this.cells[id];
        if (!c) throw Error("unbound slot");
        c.value = value;
        if (!c.pending && (!c.ready || c.last !== value || (c.read && c.read(c.node) !== value))) {
            c.pending = true;
            this.queue.push(id);
        }
    };
    Island.prototype.flush = function () {
        if (this.dead || this.hidden || this.writing || !this.queue.length) return;
        var q = this.queue, n = 0, c, v, count = 0, ticket;
        this.writing = true;
        try {
            while (n < q.length && !this.dead && !this.hidden) {
                if (++count > 2 * this.cells.length + 16) throw Error("cyclic display writes");
                c = this.cells[q[n++]];
                c.pending = false;
                v = c.value;
                if (!c.node || c.node.mPrivate_IsDestroyed) { c.ready = false; continue; }
                if (c.ready && c.last === v && (!c.read || c.read(c.node) === v)) continue;
                c.ready = false;
                ticket = this.generation;
                try { c.apply(c.node, v); }
                catch (err) {
                    if (ticket === this.generation && !this.dead && !c.pending) { c.pending = true; --n; }
                    if (ticket !== this.generation) n = 0;
                    throw err;
                }
                if (ticket !== this.generation) { n = 0; continue; }
                c.last = v;
                c.ready = true;
            }
        } finally {
            if (n === q.length) q.length = 0;
            else if (n) q.splice(0,n);
            this.writing = false;
        }
    };
    Island.prototype.sleep = function () { this.hidden = true; };
    Island.prototype.beforeShow = function () { this.hidden = false; this.flush(); };
    Island.prototype.invalidate = function () {
        var i;
        this.generation++;
        for (i = 0; i < this.cells.length; ++i) {
            this.cells[i].ready = this.cells[i].pending = false;
            this.cells[i].last = this.cells[i].value = void 0;
        }
        this.queue.length = 0;

        return this.generation;
    };
    Island.prototype.dispose = function () {
        this.dead = true;
        this.generation++;
        this.cells.length = this.queue.length = 0;
    };

    // Compile an immutable query shape once; only repeated scalar bin reads share a result.
    // The caller owns the batch. No cached values live across calls.
    function ReadPlan(paths) {
        var seen = {}, n, path, share, index;
        this.full = paths.slice();
        this.unique = [];
        this.order = [];
        for (n = 0; n < paths.length; ++n) {
            path = paths[n];
            share = typeof path === "string" && /^binAmount\/[0-9]+$/.test(path);
            index = share ? seen[path] : void 0;
            if (typeof index !== "number") {
                index = this.unique.push(path) - 1;
                if (share) seen[path] = index;
            }
            this.order.push(index);
        }
    }
    ReadPlan.prototype.run = function (manager, done) {
        var order = this.order;
        if (!manager.mUseClientCallback || this.full.length === this.unique.length)
            return manager.RequestGameData(this.full,done);
        return manager.RequestGameData(this.unique,function (rows) {
            var out = Array(order.length), i;
            for (i = 0; i < order.length; ++i) out[i] = rows[order[i]];
            done(out);
        });
    };

    // Preserve V2 registration order, even when callbacks change the list while iterating.
    function lower(a, x) {
        var lo = 0, hi = a.length, mid;
        while (lo < hi) {
            mid = (lo + hi) >>> 1;
            if (a[mid] < x) lo = mid + 1; else hi = mid;
        }
        return lo;
    }
    function Clock(list) {
        this.list = list;
        this.active = [];
        this.revision = 0;
    }
    Clock.prototype.add = function (a) {
        a._scpClock = this;
        if (a.IsPlaying()) this.toggle(a, true);
    };
    Clock.prototype.toggle = function (a, on) {
        var i = this.list.indexOf(a), slots = this.active, k;
        if (i < 0) return;
        k = lower(slots,i);
        if (on === (slots[k] === i)) return;
        if (on) slots.splice(k,0,i); else slots.splice(k,1);
        ++this.revision;
    };
    Clock.prototype.remove = function (i) {
        var slots = this.active, k = lower(slots,i);
        this.list[i]._scpClock = null;
        if (slots[k] === i) slots.splice(k,1);
        while (k < slots.length) --slots[k++];
        ++this.revision;
    };
    Clock.prototype.tick = function (dt) {
        var slots = this.active, list = this.list, end = list.length, pos = 0, i, rev;
        while (pos < slots.length && (i = slots[pos]) < end) {
            rev = this.revision;
            list[i].Update(dt);
            pos = this.revision === rev ? pos + 1 : lower(slots, i + 1);
        }
    };
    return {Island:Island, ReadPlan:ReadPlan, Clock:Clock};
}());
