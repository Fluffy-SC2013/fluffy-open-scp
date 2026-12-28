/* OpenSCP UI Fast EA v2. Only the animation deserializer sees this short-lived table. */
scrui._scpIndex2=function(ctx,list){
    var root=ctx.mCurRootControl,n=0,i,j,o,table={},ok=true;
    if(!root||ctx.mAnimationsAllowRootReference||scrui.IsEditorEnabled())return ctx;
    for(i=0;i<list.length;++i){
        o=list[i].animationObj;
        if(o.playImmediately)return ctx;
        if(o.triggerObjectIID!==-1)++n;
        if(o.reverseTriggerObjectIID!==-1)++n;
        if(o.controlTimelines)n+=o.controlTimelines.length;
    }
    if(n<8)return ctx;
    function add(node){
        var id=node.mInstanceID,children=node.mChildren,k;
        if(typeof id!=="number"||table[id]){ok=false;return;}
        table[id]=node;
        if(node!==root&&node instanceof scrui.cLayout)return;
        if(children)for(k=0;k<children.length&&ok;++k)add(children[k]);
    }
    add(root);
    return ok?{mCurRootControl:root,mAnimationsAllowRootReference:false,_scpRefs2:table}:ctx;
};
scrui._scpTiming2=function(anim){
    var id=anim.mID,glow=id===245429366,panel=id===250100054,my=id===232117538,
        hover=anim.mTriggerType===3&&anim.mReverseTriggerType===4,
        groups=anim.mControlTimelines,i,j,k,p,keys,t,ms,ratio;
    if(!(glow||panel||my||hover)||anim.mLooping||!groups||scrui.IsEditorEnabled())return;
    ms=anim.GetDurationMS();
    if(glow&&ms===500)ratio=0.36;
    else if(panel&&anim.mTriggerType===12&&anim.mReverseTriggerType===13&&
        (ms===333||ms===367||ms===433||ms===567))ratio=0.48;
    else if(my&&ms===1067)ratio=0.42;
    else if(hover&&ms>=80&&ms<=300)ratio=0.68;
    else return;
    for(i=0;i<groups.length;++i)for(j=0;j<groups[i].mPropertyTimelines.length;++j){
        p=groups[i].mPropertyTimelines[j];
        if(!glow&&!panel&&!my&&!/^(controlScale|controlOpacity|controlTop|controlLeft|animationAudioEvent|animationAudioEventReverse)$/.test(p.mPropertyID))return;
        keys=p.mKeyFrames;
        for(k=0;k<keys.length;++k){
            t=keys[k].mTimeMS;
            if(keys[k].mID||k&&Math.round(t*ratio)<=Math.round(keys[k-1].mTimeMS*ratio))return;
        }
    }
    for(i=0;i<groups.length;++i)for(j=0;j<groups[i].mPropertyTimelines.length;++j){
        p=groups[i].mPropertyTimelines[j];keys=p.mKeyFrames;
        for(k=0;k<keys.length;++k){
            t=keys[k].mTimeMS;
            keys[k].mTimeMS=glow&&p.mPropertyID==="controlOpacity"&&k===1&&keys.length===3&&t===167&&keys[0].mTimeMS===0&&keys[2].mTimeMS===500?8:Math.round(t*ratio);
        }
    }
};
scrui._scpAnimSet2=function(track,g,node,v){
    var prop=track.mPropertyID,el=node.mRootElement,s=el&&el.style,base=scrui.cControlBase.prototype,
        axis=prop==="controlLeft",a,b,c,d,prev;
    if(track.mExposedPropIndex===-1&&s&&typeof v==="number"&&isFinite(v)){
        if((axis||prop==="controlTop")&&node.SetPosition===base.SetPosition&&!node.mCSSBorders&&!node.mBorderWidth){
            a=axis?v:node.mLeft;b=axis?node.mTop:v;c=node.mWidth;d=node.mHeight;
            if(a===node.mLeft&&b===node.mTop)return;
            prev=track._scpMove2;
            if(prev&&prev.el===el&&prev.parent===node.mParentControl&&prev.w===c&&prev.h===d&&
               prev.x===node.mHorizontalPinType&&prev.y===node.mVerticalPinType&&c>=0&&d>=0){
                if(axis)s.left=a.toFixed(2)+"px";else s.top=b.toFixed(2)+"px";
                node.mLeft=a;node.mTop=b;node.Private_InitializeOffsets();return;
            }
            g.mSet(node,v);
            track._scpMove2={el:el,parent:node.mParentControl,w:node.mWidth,h:node.mHeight,x:node.mHorizontalPinType,y:node.mVerticalPinType};
            return;
        }
        if(prop==="controlScale"&&node.SetScale===base.SetScale){
            if(node.mScale===v&&track._scpScale2===el)return;
            g.mSet(node,v);track._scpScale2=el;return;
        }
    }
    g.mSet(node,v);
};
