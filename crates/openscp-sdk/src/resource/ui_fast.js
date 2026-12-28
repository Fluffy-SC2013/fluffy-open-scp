/* OpenSCP UI Fast 3.3. ES5. Each cache belongs to its view, row or label. */
;(function (city, reactive, controls, numbers) {
    if (typeof simcity === "undefined" || typeof scrui === "undefined") return;
    if (city) {
        if (!simcity.BootstrapUIHandler) return;
        var boot = simcity.BootstrapUIHandler.prototype, init = boot.InitGlobalUI;
        if (typeof init !== "function") return;
        boot.InitGlobalUI = function () {
            boot.InitGlobalUI = init;
            var manager = scrui.cAnimationManager && scrui.cAnimationManager.prototype;
            var previous = manager && manager.Update;
            var result = init.apply(this, arguments);
            // The 3.1 scheduler is transactional. Respect its no-op and rollback paths.
            if (manager && previous !== manager.Update && scrui.IsClientAttached()) install();
            return result;
        };
    } else install();

    function install() {
        if (!scrui.cControlBase || !scrui.cLocaleString || !Object.getOwnPropertyDescriptor) return;
        var p = scrui.cControlBase.prototype, locale = scrui.cLocaleString.prototype;
        var find = p.FindControlByID, process = locale.ProcessText, translate = locale.TranslateToken;
        var formatter = scrui.cLocaleManager.prototype.FormatValue, localize = scrui.LocalizeNumber;
        var changes = [], applied = 0;
        function stage(obj, key, fn) {
            if (typeof obj[key] !== "function") throw Error(key);
            changes.push({obj:obj,key:key,previous:obj[key],next:fn});
        }

        // Build only for a repeatedly queried subtree. First depth-first match wins.
        // No process-wide table, no detached controls held by another panel.
        function lookup(id) {
            if (typeof id !== "number" || id !== id || !this.mChildren ||
                this.mPrivate_IsDestroyed || !this.mChildren.length) return find.call(this,id);
            var table = this._u33ids, todo, node, kids, i, key, count = 0;
            if (!table) {
                if (!this._u33warm || this._u33warm < 3) {
                    this._u33warm = (this._u33warm || 0) + 1;
                    return find.call(this,id);
                }
                table = {};
                todo = [this];
                while (todo.length) {
                    node = todo.pop();
                    if (!node) continue;
                    if (++count > 2048) {
                        this._u33ids = true;
                        return find.call(this,id);
                    }
                    key = node.mControlID;
                    if (typeof key === "number" && !table[key]) table[key] = node;
                    kids = node.mChildren;
                    if (kids) for (i = kids.length; i > 0;) todo.push(kids[--i]);
                }
                this._u33ids = table;
            }
            if (table === true) return find.call(this,id);
            node = table[id];
            return node && node.mControlID === id && !node.mPrivate_IsDestroyed ? node : null;
        }
        function mutation(key) {
            var fn = p[key];
            stage(p,key,function () {
                var n = this;
                while (n) {
                    if (n._u33ids) { n._u33ids = null; n._u33warm = 0; }
                    n = n.mParentControl;
                }
                if (key === "DestroyControl") {
                    if (this._u33budget) this._u33budget = null;
                    if (this._u33cars) this._u33cars = null;
                }
                return fn.apply(this,arguments);
            });
        }

        // Only read ordinary own data fields. Keep GetText, SetText, every
        // command and every animation trigger in the game's original order.
        function processLabel(raw,args) {
            if (typeof raw !== "string" || !args || typeof args !== "object" ||
                !this.mLoaded || this.mRawString !== raw || this.TranslateToken !== translate ||
                args.hasOwnProperty !== Object.prototype.hasOwnProperty ||
                raw.length > 256 || raw.indexOf("~") < 0) return process.call(this,raw,args);
            var cell = this._u33label, fields, parts, i, token, d, value, dirty, out;
            var m = scrui.gUIManager.mLocaleManager, g = goog.i18n, nf = g.NumberFormat;
            if (!cell || cell.raw !== raw) {
                fields = [];
                parts = raw.split("~");
                if (parts.length % 2 && parts.length <= 13 && !/[\^\[\]]/.test(raw)) {
                    for (i=1; i<parts.length; i+=2) {
                        token = /^([a-zA-Z0-9_]+)(:number)?$/.exec(parts[i]);
                        if (!token || (token[2] ? !numbers : !reactive)) {fields=[];break;}
                        fields.push(token[1]);
                    }
                }
                cell = this._u33label = {raw:raw,keys:fields,prev:[],next:[],valid:false};
            }
            fields = cell.keys;
            if (!fields.length || m.FormatValue !== formatter ||
                (m.mValueFormatters && m.mValueFormatters.number) || scrui.LocalizeNumber !== localize)
                return process.call(this,raw,args);
            dirty = !cell.valid || cell.symbols !== g.NumberFormatSymbols ||
                cell.lang !== m.mLocaleCode || cell.ascii !== nf.enforceAsciiDigits_;
            for (i=0; i<fields.length; ++i) {
                d = Object.getOwnPropertyDescriptor(args,fields[i]);
                value = d && d.value;
                if (typeof value !== "number" || !isFinite(value) || (value===0 && 1/value<0))
                    return process.call(this,raw,args);
                if (cell.prev[i] !== value) dirty = true;
                cell.next[i] = value;
            }
            if (!dirty) return cell.out;
            out = process.call(this,raw,args);
            cell.symbols = g.NumberFormatSymbols; cell.lang = m.mLocaleCode;
            cell.ascii = nf.enforceAsciiDigits_; cell.out = out;
            parts = cell.prev; cell.prev = cell.next; cell.next = parts;
            cell.valid = true;
            return out;
        }

        // A synchronous snapshot is one batch. Recompute only the affected
        // sums. An unchanged sum does not invalidate the shared bar scale.
        function totals(panel,data) {
            var root = panel.rootControl, defs = simcity.cBudgetPanel.kBudgetLineItemDef;
            if (!root || !data) return null;
            var plan = root._u33budget, ids = Object.keys(defs), i, j, k, def, list, cell, row;
            var value, changed, sum, dirty = false, max = 0;
            if (!plan || plan.defs !== defs || plan.rows.length !== ids.length) {
                plan = root._u33budget = {defs:defs,rows:[],cells:[],max:0};
            }
            for (i=0; i<ids.length; ++i) {
                def = defs[ids[i]];
                row = plan.rows[i];
                if (!row || row[0] !== ids[i]) {
                    row = plan.rows[i] = [ids[i],0,0];
                    dirty = true;
                }
                for (j=0; j<2; ++j) {
                    list = j ? def.expenses : def.income;
                    cell = plan.cells[i*2+j];
                    if (!cell) cell = plan.cells[i*2+j] = [];
                    changed = cell.length !== list.length;
                    for (k=0; k<list.length; ++k) {
                        value = data[list[k]];
                        if (typeof value !== "number" || !isFinite(value)) {
                            root._u33budget = null;
                            return null;
                        }
                        if (cell[k] !== value) {cell[k] = value; changed = true;}
                    }
                    if (changed || row[j+1] !== cell.sum) {
                        cell.length = list.length;
                        for (sum=0,k=0; k<cell.length; ++k) sum += cell[k];
                        cell.sum = sum;
                        if (row[j+1] !== sum) {row[j+1] = sum; dirty = true;}
                    }
                }
            }
            if (dirty) {
                for (i=0; i<plan.rows.length; ++i) {
                    row = plan.rows[i];
                    if (row[2] > max) max = row[2];
                    if (row[1] > max) max = row[1];
                }
                plan.max = max;
            }
            return plan;
        }
        function vehicle(owner,i,total,taken) {
            if (typeof total !== "number" || typeof taken !== "number")
                return " "+(total-taken)+"/"+total;
            var rows = owner._u33cars || (owner._u33cars=[]), prev = rows[i];
            if (prev && prev.total === total && prev.taken === taken) return prev.value;
            prev = rows[i] = {total:total,taken:taken,value:" "+(total-taken)+"/"+total};
            return prev.value;
        }
        try {
            if (controls) {
                stage(p,"FindControlByID",lookup);
                mutation("Private_AddChild"); mutation("Private_RemoveChild");
                mutation("Private_InsertChildAfter"); mutation("Private_InsertChildBefore");
                mutation("DestroyChildren"); mutation("DestroyControl"); mutation("SetControlID");
            }
            if (reactive || numbers) stage(locale,"ProcessText",processLabel);
            /*bindings*/
            for (; applied<changes.length; ++applied) {
                var r=changes[applied];
                r.obj[r.key]=r.next;
                if (r.obj[r.key]!==r.next) throw Error(r.key);
            }
        } catch (error) {
            while (applied>0) {
                var old=changes[--applied];
                old.obj[old.key]=old.previous;
            }
        }
        changes.length=0;
    }
}(/*city*/false,/*reactive*/false,/*controls*/false,/*numbers*/false));
