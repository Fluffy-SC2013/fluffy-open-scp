
/* UI Fast V3.1. Install only after the city's finalized event or its initial ready check. */
;(function () {
    if (typeof simcity === "undefined" || typeof scrui === "undefined" ||
        !simcity.BootstrapUIHandler || !scrui.IsClientAttached || !scrui.IsClientAttached()) return;
    var boot = simcity.BootstrapUIHandler.prototype, start = boot.InitGlobalUI;
    if (typeof start !== "function" || start._scpV31) return;
    function ready() {
        boot.InitGlobalUI = start;
        if (scrui.IsClientAttached()) install();
        return start.apply(this, arguments);
    }
    ready._scpV31 = true;
    boot.InitGlobalUI = ready;

    function install() {
        var staged = [], applied = 0, shape = 0, formatNumber, mgr = scrui.gUIManager;
        if (!mgr || !mgr.mAnimationManager || !mgr.mLocaleManager ||
            !mgr.mLocaleManager.mValueFormatters || !simcity.cBudgetPanel ||
            !scrui.cControlBase || !scrui.cText || !scrui.cAnimation || !scrui.cAnimationManager ||
            !scrui.cLocaleString || !goog.i18n || !goog.i18n.NumberFormat ||
            mgr.mAnimationManager._clock) return;
        function stage(obj, name, fn) {
            if (!obj || typeof obj[name] !== "function" || typeof fn !== "function") throw Error(name);
            staged.push({obj:obj, name:name, old:obj[name], fn:fn});
        }
        function attach(manager) {
            var list = manager.mAnimations, c = new Clock(list), i;
            for (i=0; i<list.length; ++i) if (list[i]) c.add(list[i]);
            manager._clock = c;
            return c;
        }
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
    /* No scheduling between an input and its synchronous measurements.
   A dirty branch retains the same child order as cControlBase.Update. */
function scpDirty(parent) {
    while (parent && !parent._scpBranch) {
        parent._scpBranch = true;
        parent = parent.mParentControl;
    }
    return true;
}
function scpVisit(node, dt) {
    var list = node.mChildren, child, i, n;
    if (!list) return;
    node._scpBranch = false;
    if (!list || !node.mIsVisible) return;
    for (i = 0, n = list.length; i < n; ++i) {
        child = list[i];
        if (child.Update !== scrui.cControlBase.prototype.Update && child.Update !== scrui.cText.prototype.Update) {
            scpDirty(node);
            child.Update(dt);
        } else if (child._scpBranch !== false || child.mTextComponentsNeedUpdate) {
            child.Update(dt);
        }
    }
}@@R@@

        try {
            stage(scrui.cAnimationManager.prototype,"Update",function(a){var clock=this._clock||attach(this);clock.tick(a)});
stage(scrui.cAnimationManager.prototype,"AddAnimation",function(a){var clock=this._clock||attach(this);@@S:331364:65@@clock.add@@S:331425:67@@);
stage(scrui.cAnimationManager.prototype,"RemoveAnimation",function(a){var clock=this._clock||attach(this);a=this.mAnimations.indexOf(a);return-1!==a?(clock.remove(a),this.mAnimations.splice(a,1),!0):!1});
stage(scrui.cAnimation.prototype,"Start",@@S:339278:268@@_scpClock&&this._scpClock.toggle(this,true)@@S:339540:159@@);
stage(scrui.cAnimation.prototype,"Stop",@@S:339734:150@@_scpClock&&this._scpClock.toggle(this,false)@@S:339878:327@@);
stage(scrui.cControlBase.prototype,"Update",function(a){if(this._scpBranch!==false)scpVisit(this,a)});
stage(scrui.cControlBase.prototype,"Private_AddChild",function(a){++shape;@@S:380860:78@@;scpDirty(this)});
stage(scrui.cControlBase.prototype,"Private_InsertChildAfter",function(a,b){++shape;@@S:381010:217@@;scpDirty(this)});
stage(scrui.cControlBase.prototype,"Private_InsertChildBefore",function(a,b){++shape;@@S:381300:165@@;scpDirty(this)});
stage(scrui.cControlBase.prototype,"SetVisibility",@@S:386278:81@@&&(this._scpBranch=true,scpDirty(this.mParentControl))@@S:386357:688@@);
stage(scrui.cText.prototype,"SetTextWrap",@@S:515785:238@@scpDirty(this.mParentControl))});
stage(scrui.cText.prototype,"SetTextOverflowEllipsis",@@S:516076:371@@scpDirty(this.mParentControl)}});
stage(scrui.cText.prototype,"Private_SetHorizontalAlignment",@@S:516507:135@@scpDirty(this.mParentControl))});
stage(scrui.cText.prototype,"Private_SetVerticalAlignment",@@S:516698:131@@scpDirty(this.mParentControl))});
stage(scrui.cText.prototype,"SetRawText",@@S:517180:229@@scpDirty(this.mParentControl)@@S:517411:368@@);
stage(scrui.cText.prototype,"SetPosition",@@S:521775:112@@scpDirty(this.mParentControl)@@S:521889:62@@);
stage(scrui.cText.prototype,"SetVisibility",@@S:521990:125@@scpDirty(this.mParentControl)))});
stage(scrui.cControlBase.prototype,"SetControlID",function(a){++shape;@@S:370294:240@@);
stage(scrui.cControlBase.prototype,"DestroyChildren",function(){++shape;@@S:382850:121@@);
stage(scrui.cControlBase.prototype,"Private_RemoveChild",function(a){++shape;@@S:381528:170@@);
stage(scrui,"LocalizeNumber",function(a){return formatNumber(goog.i18n.NumberFormat.Format.DECIMAL,a)});
stage(scrui,"LocalizePercent",function(a){return formatNumber(goog.i18n.NumberFormat.Format.PERCENT,a)});
stage(scrui,"LocalizeCurrency",function(a){return formatNumber(goog.i18n.NumberFormat.Format.CURRENCY,a)});
            /* UI Fast EA V3.1. Retain only the active locale's four small formatter tables. */
(function () {
    var tables = [], symbols, ascii;
    formatNumber = function (kind, value) {
        var F = goog.i18n.NumberFormat, entry, index;
        if (typeof value !== "number" || !isFinite(value))
            return (new F(kind)).format(value);
        if (symbols !== goog.i18n.NumberFormatSymbols || ascii !== F.enforceAsciiDigits_) {
            symbols = goog.i18n.NumberFormatSymbols;
            ascii = F.enforceAsciiDigits_;
            tables = [];
        }
        entry = tables[kind];
        if (!entry) entry = tables[kind] = {formatter:new F(kind), keys:[], values:[]};
        index = (value === 0 && 1/value < 0) ? 32 : ((value ^ (value >>> 5)) & 31);
        if (entry.keys[index] !== value) {
            entry.values[index] = entry.formatter.format(value);
            entry.keys[index] = value;
        }
        return entry.values[index];
    };

    // Common number labels: parse only their static structure. Resolve every value,
    // including functions and global tokens, at the original synchronous call site.
    function compile(raw) {
        var parts, i, m, plan;
        if (typeof raw !== "string" || raw.length > 384 || raw.indexOf("~") < 0 ||
            /[\[\]\^\u2028\u2029]/.test(raw)) return null;
        parts = goog.string.whitespaceEscape(raw).split("~");
        if (parts.length % 2 === 0 || parts.length > 13) return null;
        plan = [parts[0]];
        for (i=1; i<parts.length; i+=2) {
            m = /^([A-Za-z0-9_]+)(?::([A-Za-z0-9_]+))?$/.exec(parts[i]);
            if (!m) return null;
            plan.push(m[1],m[2]||null,parts[i+1]);
        }
        return plan;
    }
    var proto=scrui.cLocaleString.prototype, original@@S:314325:232@@,e=d[3]@@S:314557:607@@
    stage(proto,"ProcessText",function(raw, params) {
        var plan, result, ref, i, token, fmt;
        if (typeof raw !== "string" || raw.indexOf("~") < 0) return original.call(this,raw,params);
        if (this._scpRaw3 !== raw) {
            this._scpPlan3 = compile(raw);
            this._scpRaw3 = raw;
        }
        plan = this._scpPlan3;
        if (!plan) return original.call(this,raw,params);
        result = [plan[0]];
        ref = new scrui.cReference(null);
        for (i=1; i<plan.length; i+=3) {
            token=plan[i]; fmt=plan[i+1];
            if (this.TranslateToken(token,ref,params)) {
                if (fmt!==null) ref@@S:314714:52@@ref.mValue,fmt);
                result.push(ref.mValue);
            } else result.push("~"+token+(fmt===null?"":":"+fmt)+"~");
            result.push(plan[i+2]);
        }
        return result.join("");
    });
}());
            stage(simcity,"LocalizeSimoleons",function(x){return formatNumber(goog.i18n.NumberFormat.Format.SIMOLEON,x);});

    // One compiled shape for global data bindings. A new list or mode recompiles.
    var prior=simcity.RequestDataBindingData, last=null;
    stage(simcity,"RequestDataBindingData",function(q,bindings,keys,dynamic,done){
        var mgr=scrui.gUIManager.mRequestManager, i;
        if(!mgr || !mgr.mUseClientCallback || !bindings || bindings!==simcity.kGlobalUIDataBindings || q.length<8)
            return prior.apply(this,arguments);
        if(last && last.full.length===q.length){
            for(i=0;i<q.length && last.full[i]===q[i];++i){}
            if(i!==q.length)last=null;
        }else last=null;
        if(!last)last=new ReadPlan(q);
        if(last.full.length===last.unique.length)return prior.apply(this,arguments);
        return last.run(mgr,function(rows){
            var result=simcity.Private_BuildDataBindingResults(rows,bindings,keys,dynamic);
            if(result)done(result);
        });
    });

    // A lookup table never outlives a single synchronous display pass.
    // Preserve the first depth-first match. Rebuild if a callback edits the tree.
    var scope = function(){
        var table=null, root=null, revision=-1;
        function walk(n){
            var id=n.mControlID, kids=n.mChildren, i;
            if(typeof id==="number" && !table[id])table[id]=n;
            if(kids)for(i=0;i<kids.length;++i)walk(kids[i]);
        }
        return function(n,id){
            if(typeof id!=="number" || n.FindControlByID!==scrui.cControlBase.prototype.FindControlByID)
                return n.FindControlByID(id);
            if(n!==root || revision!==shape){
                root=n;revision=shape;table={};walk(root);
            }
            var node=table[id];
            return node && node.mControlID===id && !node.mPrivate_IsDestroyed ? node : n.FindControlByID(id);
        };
    };
    stage(simcity.cBudgetPanel.prototype,"UpdateUI",function(){var scpFind=scope(),@@G:2456193:456@@@@G:2456650:509@@@@G:2457160:511@@@@G:2457672:506@@@@G:2458179:94@@scpFind(this.rootControl,@@G:2458306:264@@scpFind(this.rootControl,241966524);d=scpFind(this.rootControl,241966048);c=scpFind(this.rootControl,241966049);
e=scpFind(this.rootControl,@@G:2458743:468@@@@G:2459212:506@@@@G:2459719:112@@scpFind(this.rootControl,Number(b[0][0])).mTop;g=scpFind(this.rootControl,Number(b[0][0])).mHeight;for(d=0;d<b.length;++d)(e=scpFind(this.rootControl,@@G:2460005:236@@@@G:2460242:451@@scpFind(this.rootControl,223667544);k.UpdateLocaleText({expense:b});
b=simcity.MakeSimoleonsText(a.totalIncome);k=scpFind(this.rootControl,223732732);k.UpdateLocaleText({income:b});k=scpFind(this.rootControl,@@G:2460926:89@@scpFind(this.rootControl,241958192),k.SetVisibility(!0),k=scpFind(this.rootControl,241958193),k.SetVisibility(!1)):(k=scpFind(this.rootControl,241958192),k.SetVisibility(!1),k=scpFind(this.rootControl,241958193),k.SetVisibility(!0));
k=scpFind(this.rootControl,@@G:2461317:119@@scpFind(this.rootControl,250277955),k.SetVisibility(!0),k=scpFind(this.rootControl,250277954),k.SetVisibility(!1)):(k=scpFind(this.rootControl,250277955),k.SetVisibility(!1),k=scpFind(this.rootControl,250277954),k.SetVisibility(!0));k=scpFind(this.rootControl,@@G:2461736:58@@
k.SetRawText(b);0>a.profitThisMonth?(k=scpFind(this.rootControl,250277412),k.SetVisibility(!0),k=scpFind(this.rootControl,250277413),k.SetVisibility(!1)):(k=scpFind(this.rootControl,250277412),k.SetVisibility(!1),k=scpFind(this.rootControl,250277413),k.SetVisibility(!0));k=scpFind(this.rootControl,@@G:2462135:70@@scpFind(this.rootControl,@@G:2462238:85@@@@G:2462324:533@@@@G:2462858:503@@@@G:2463362:510@@@@G:2463873:238@@);
    stage(simcity,"HandleDataBindingResults",function(a,b,c,d){var scpFind=c.length>=8?scope():null;@@G:1550079:88@@scpFind?scpFind(b,f.controlID):@@G:1550167:229@@);

// Cache the spelling of two scalar queries. Values always come from the client.
var bins = {}, resources = {}, names = 0;
var makePath = function (parts) {
    var table, id, value;
    if (parts.length === 2 && typeof parts[1] === "number") {
        if (parts[0] === "binAmount") table = bins;
        else if (parts[0] === "resourceAmount") table = resources;
        if (table) {
            id = parts[1];
            value = table[id];
            if (typeof value === "string") return value;
            value = scrui.BuildRequestQuery(parts);
            if (names < 256) {
                table[id] = value;
                ++names;
            }
            return value;
        }
    }
    return scrui.BuildRequestQuery(parts);
};
var generate = simcity.GenerateDataBindingQueries;
stage(simcity,"GenerateDataBindingQueries",function(a,b,c,d,e,f){if(a!==simcity.kGlobalUIDataBindings || c!==null || e!==false || f!=="queries")return generate.apply(this,arguments);@@G:1548193:353@@makePath(n[o])),g++}}});@@R@@

            staged.forEach(function (entry) {
                if (entry.obj === simcity && entry.name === "LocalizeSimoleons" &&
                    mgr.mLocaleManager.mValueFormatters.simoleons === entry.old)
                    stage(mgr.mLocaleManager.mValueFormatters, "simoleons", entry.fn);
            });
            for (; applied < staged.length; ++applied) {
                var r = staged[applied];
                r.obj[r.name] = r.fn;
                if (r.obj[r.name] !== r.fn) throw Error(r.name);
            }
        } catch (err) {
            while (applied > 0) {
                var old = staged[--applied];
                old.obj[old.name] = old.old;
            }
        }
        staged.length = 0;
    }
}());@@R@@
