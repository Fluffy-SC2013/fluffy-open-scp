
/* UI Fast 3.2. Only the outgoing view, between Show and Hide. */
;(function(){
    if(typeof simcity==="undefined" || !simcity.cLoadingScreenUIHandler)return;
    var p=simcity.cLoadingScreenUIHandler.prototype,show=p.Show,hide=p.Hide;
    function watched(a){
        var key;
        for(key in a.mEventCallbacks)if(a.mEventCallbacks[key] && a.mEventCallbacks[key].length)return true;
        return false;
    }
    function decoration(a){
        if(!a || !a.mLooping || a.mID!==0 || a.mControlTimelines.length!==1 || watched(a))return null;
        var t=a.mControlTimelines[0],c=t.mAnimatedControl,arr=t.mPropertyTimelines,i,j,q;
        if(!c || !arr.length)return null;
        for(i=0;i<arr.length;++i){
            q=arr[i];
            if(q.mPropertyID!=="controlTranslateX" && q.mPropertyID!=="controlOpacity")return null;
            for(j=0;j<q.mKeyFrames.length;++j)if(q.mKeyFrames[j].mID!==0)return null;
        }
        return {item:a,target:c,until:a.GetDurationMS(),pending:false};
    }
    function hidden(c,panel){
        var off=false;
        for(;c;c=c.mParentControl){
            if(c===panel || c.mVisibilityPauseCount>0)return false;
            if(!c.mIsVisible)off=true;
        }
        return off;
    }
    function enter(handler){
        var am=scrui.gUIManager.mAnimationManager, panel=handler.GetPanelControl();
        if(!panel || !am || am.Update!==scrui.cAnimationManager.prototype.Update)return;
        var list=am.mAnimations, slots=[], normal=am.Update, wasOwn=am.hasOwnProperty("Update"), i;
        for(i=0;i<list.length;++i)slots[i]=decoration(list[i]);
        function update(dt){
            if(!handler.mRunning)return normal.call(this,dt);
            for(var i=0,end=list.length,a,b;i<end;++i){
                a=list[i];
                if(!a || !a.IsPlaying())continue;
                b=slots[i];
                if(b && b.item===a && dt>0 && a.mLooping && a.mStopTimeMS===null && a.mPlayDirection===1 &&
                   a.mCurrentTimeMS+dt<b.until && !b.target.mPrivate_IsDestroyed &&
                   hidden(b.target,panel) && !watched(a)){
                    a.mCurrentTimeMS+=dt;b.pending=true;
                }else{
                    a.Update(dt);
                    if(b && b.item===a)b.pending=false;
                }
            }
        }
        handler._release32=function(){
            handler._release32=null;
            if(am.Update===update){
                if(wasOwn)am.Update=normal;else delete am.Update;
            }
            for(var j=0,b;j<slots.length;++j){
                b=slots[j];
                if(b && b.pending && !b.target.mPrivate_IsDestroyed && b.item.IsPlaying() &&
                   list.indexOf(b.item)>=0 && !b.item.mUpdating)b.item.Update(0);
            }
            slots.length=0;
        };
        am.Update=update;
    }
    p.Show=function(){
        if(this._release32)this._release32();
        var r=show.apply(this,arguments);
        if(this.mRunning && scrui.IsClientAttached())enter(this);
        return r;
    };
    p.Hide=function(){
        if(this._release32)this._release32();
        return hide.apply(this,arguments);
    };
}());@@R@@@@LF@@
