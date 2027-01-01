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
}
