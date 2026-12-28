
;(function () {
    var R = simcity.cRolloverUI, P = simcity.cToolPaletteUIHandler;
    if (!R || !P || !simcity.cCategoryQueryingHandler || !scrui.IsClientAttached()) return;

    // Keep command dispatch and asynchronous transports outside this optimization.
    function readCategory(q, bindings, keys, dynamic, done) {
        if (q.length < 12 || !scrui.gUIManager.mRequestManager.mUseClientCallback)
            return simcity.RequestDataBindingData(q, bindings, keys, dynamic, done);
        var seen = {}, reduced = null, order = null, i, key, j;
        for (i = 0; i < q.length; ++i) {
            key = q[i];
            if (typeof key === "string" && key.indexOf("binAmount/") === 0) {
                j = seen[key];
                if (typeof j === "number") {
                    if (!reduced) {
                        reduced = q.slice(0, i);
                        order = [];
                        for (var t = 0; t < i; ++t) order.push(t);
                    }
                    order.push(j);
                    continue;
                }
                seen[key] = reduced ? reduced.length : i;
            }
            if (reduced) { order.push(reduced.length); reduced.push(key); }
        }
        if (!reduced) return simcity.RequestDataBindingData(q, bindings, keys, dynamic, done);
        scrui.RequestGameData(reduced, function (values) {
            var restored = [], n;
            for (n = 0; n < order.length; ++n) restored.push(values[order[n]]);
            var result = simcity.Private_BuildDataBindingResults(restored, bindings, keys, dynamic);
            if (result) done(result);
        });
    }
    @@G:78139:519@@@@G:78659:522@@@@G:79182:111@@readCategory@@G:79323:368@@@@G:79692:378@@

    function arrow(root, right) {
        var prop = right ? "_scpRight1" : "_scpLeft1";
        var ctl = root[prop], id = right ? R.kWinRightPointer : R.kWinLeftPointer;
        if (!ctl || ctl.mPrivate_IsDestroyed || ctl.mControlID !== id) {
            ctl = root.FindControlByID(id);
            root[prop] = ctl;
        }
        return ctl;
    }
    @@G:2729755:513@@@@G:2730269:517@@@@G:2730787:127@@arrow(d.mCurrentLayout,true),m=arrow(d.mCurrentLayout,false@@G:2731055:236@@@@G:2731292:540@@@@G:2731833:510@@@@G:2732344:548@@
g.SetVisibility(e[25])}})}};@@G:2737548:174@@arrow(this.mCurrentLayout,true),f=arrow(this.mCurrentLayout,false@@G:2737869:201@@@@G:2738071:506@@@@G:2738578:507@@@@G:2739086:536@@
    var anchorQuery = [R.kRolloverQueries[0]];
    @@G:2737166:147@@anchorQuery,function(c){var d=c[0@@G:2737385:150@@))})}});

    // Reuse the initial, untouched preview. Later reuse requires unchanged render inputs.
    @@G:703180:506@@@@G:703687:528@@@@G:704216:176@@_scpPristine1=true@@G:704370:81@@
    var originalPreview = P.prototype.UpdateRollover;
    function signature(handler, button, data, state, large) {
        if (!state || state.isLocked || state.isLockedByAchievement || large ||
            !data[4] || !data[4].toolInfo || data[4].toolInfo.isLocked ||
            data[4].toolInfo.achievementLock || data[4].toolInfo.amountForUpgrade >= 0 ||
            (button.mUnlockWindowContainer && button.mUnlockWindowContainer.mIsVisible)) return null;
        try {
            var xy = button.GetAbsolutePosition(), cost = data[5], layout = handler.mRolloverLayout;
            return JSON.stringify([button.mUserData, button.mInstanceID, xy[0], xy[1],
                scrui.GetClientWidth(), scrui.GetClientHeight(), layout.mParentControl.mWidth,
                layout.mParentControl.mHeight, data[0], data[1], data[2], data[3], data[4],
                cost.cost, cost.cost >= cost.simoleons.amount, data[6], data[7]]);
        } catch (ignore) { return null; }
    }
    P.prototype.UpdateRollover = function (tick) {
        var self = this, old = self.mRolloverLayout, button = self.mRolloverButton;
        if (!old || old.mIsVisible || !button) return;
        var id = button.mUserData, large = simcity.kSuperSellSheets[scrui.DecimalToHex(id)];
        var bindings = simcity.kPaletteRolloverDataBindings;
        if (!scrui.gUIManager.mRequestManager.mUseClientCallback || bindings.length !== 8 ||
            bindings[5] !== simcity.PaletteRolloverCost || bindings[6] !== simcity.PaletteRolloverMaintenanceCost)
            return originalPreview.call(self, tick);
        var queries = [], keys = [];
        simcity.GenerateDataBindingQueries(bindings, queries, {argumentList:[id]}, keys, false);
        if (!queries.length) return originalPreview.call(self, tick);
        simcity.RequestDataBindingData(queries, bindings, keys, false, function (data) {
            if (self.mRolloverLayout !== old || old.mPrivate_IsDestroyed ||
                self.mRolloverButton !== button || button.mPrivate_IsDestroyed || button.mUserData !== id) return;
            var state = self.mToolUnlockInfoArray[id];
            var key = signature(self, button, data, state, large);
            if (key !== null && key === old._scpPreview1 && old._scpToken1 && old._scpToken1 === button._scpToken1) {
                old.SetVisibility(true);
                return;
            }
            var parent = old.mParentControl, layout = old;
            if (!old._scpPristine1 || large) {
                old.DestroyControl();
                layout = self.mRolloverLayout = gUIManager.LoadAndCacheLayout(
                    large ? "Layouts/PaletteRolloverPreviewLarge.js" : "Layouts/PaletteRolloverPreview.js", parent);
            }
            layout._scpPristine1 = false;
            layout.SetVisibility(false);
            layout.SetVisibility(true);
            simcity.HandleDataBindingResults(data, layout, bindings, false);
            if (state) self.UpdateRolloverWindow(state.isLocked, state.isLockedByAchievement, large || null);
            if (key !== null && layout.mIsVisible && !layout.mPrivate_IsDestroyed) {
                layout._scpPreview1 = key;
                layout._scpToken1 = button._scpToken1 = {};
            }
        });
    };
    simcity.PaletteRolloverCost.queries=@@G:789021:69@@@@G:789146:60@@;
simcity.PaletteRolloverMaintenanceCost.queries=function(a){return{@@G:789856:97@@;
}());@@LF@@
