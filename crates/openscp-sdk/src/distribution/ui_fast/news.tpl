
/* UI Fast 3.2: only activated when the city becomes ready. */
;(function(){
    if (typeof simcity==="undefined" || !simcity.BootstrapUIHandler) return;
    var boot=simcity.BootstrapUIHandler.prototype, start=boot.InitGlobalUI;
    if(typeof start!=="function")return;
    boot.InitGlobalUI=function(){
        boot.InitGlobalUI=start;
        if(scrui.IsClientAttached() && simcity.cNewspaperUIHandler && simcity.cToolPaletteUIHandler) install();
        return start.apply(this,arguments);
    };
    function install(){
        var n=simcity.cNewspaperUIHandler.prototype, t=simcity.cToolPaletteUIHandler.prototype;
        var oldInit=n.Init, oldEnd=n.Shutdown, oldTick=n.Update, oldPaint=n.showStories, oldAdd=n.addPane;
        var stop=scrui.cAnimation.kEventStopped, C=simcity.cNewspaperUIHandler;
        function once(a,k,fn){
            if(!a)return;
            var list=a.mEventCallbacks && a.mEventCallbacks[k];
            if(!list || list.indexOf(fn)<0)a.RegisterEventCallback(k,fn);
        }
        function tickerDone@@G:3336701:53@@
        function track(owner,which){
            var a=gUIManager.FindAnimationByID(C.kWindowPopoutAnim);
            if(!a)return;
            if(owner._newsAnim32 && owner._newsAnim32!==a)untrack(owner);
            owner._newsAnim32=a;
            if(which===1)once(a,stop,tickerDone);
            else {
                if(!owner._newsDone32)owner._newsDone32=function(){
                    if(owner.IsShowing())owner.mPaneAddedWhileNewsVisible=false;
                };
                once(a,stop,owner._newsDone32);
            }
        }
        function untrack(owner){
            var a=owner._newsAnim32;
            if(a && a.mEventCallbacks){
                a.UnregisterEventCallback(stop,tickerDone);
                if(owner._newsDone32)a.UnregisterEventCallback(stop,owner._newsDone32);
            }
            owner._newsAnim32=owner._newsDone32=null;
        }
        var paint=function(first,last@@G:3333221:135@@first;b<last;++b){var c=this.mArticleWindowLayouts[b%this.mArticleWindowLayouts.length];if(unchanged(c,b,this))continue;c.mUserData=b;if(c.mLeft!==b*c.mWidth)c.SetPosition(b*c.mWidth,0)@@G:3333417:1355@@
        function unchanged(row,b,h){
            var x=h.mStoryQueue[b],last=row._news32;
            if(!x)return false;
            var selected=b===h.mSelectedStory, shown=!(h.mPaneAddedWhileNewsVisible && b===0);
            if(last && !selected && !last.hover && row.mUserData===b && row.mLeft===row.mWidth*b &&
               row.mIsVisible===shown && last.item===x && last.time===x.mTime && last.text===x.mPopoutText &&
               last.fresh===x.mIsNew && last.img===x.mPopoutThumbnail && last.zoom===x.mSpeechBalloon && last.link===x.mHyperLink)return true;
            last=last || (row._news32={});
            last.item=x;last.time=x.mTime;last.text=x.mPopoutText;last.fresh=x.mIsNew;
            last.img=x.mPopoutThumbnail;last.zoom=x.mSpeechBalloon;last.link=x.mHyperLink;last.hover=selected;
            return false;
        }
        function view(owner){
            var win=owner.mArticleContainerWindow,el=win && win.mRootElement;
            if(!el || !el.addEventListener || !el.removeEventListener || !el.appendChild)return null;
            var rows=owner.mArticleWindowLayouts, span=document.createElement("div");
            span.style.position="absolute";span.style.top="0px";span.style.visibility="hidden";
            span.style.width="1px";span.style.height="1px";span.style.left="0px";span.style.pointerEvents="none";
            el.appendChild(span);
            var width=0,oldWidth=0,first=-1,end=-1,pending=true,painting=false,dead=false;
            function make(){
                var row@@G:3328243:61@@win);
                rows.push(row);width=row.mWidth;
            }
            function size(){return el.clientWidth || win.mWidth}
            function flush(force){
                if(force)pending=true;
                if(dead || painting || !owner.IsShowing() || !owner.mStoryCount)return;
                painting=true;
                try{
                    var count=owner.mStoryCount;
                    if(!rows.length)make();
                    var w=size(),cap=width>0&&w>0?Math.min(count,Math.ceil(w/width)+3):count;
                    if(oldWidth!==w){pending=true;oldWidth=w}
                    while(rows.length<cap)make();
                    cap=rows.length;
                    var left=width>0?Math.floor((el.scrollLeft||0)/width):0;
                    var x=Math.max(0,Math.min(count-cap,left-1)),y=Math.min(count,x+cap);
                    if(!pending && first===x && end===y && owner.mSelectedStory<0)return;
                    var pos=Math.max(0,count*width-1)+"px";
                    if(span.style.left!==pos)span.style.left=pos;
                    pending=false;first=x;end=y;
                    paint.call(owner,x,y);
                }finally{painting=false}
            }
            function scroll(){flush(false)}
            el.addEventListener("scroll",scroll,false);
            return {
                invalidate:function(){pending=true},
                show:function(){flush(true)},
                update:function(){if(pending || oldWidth!==size())flush(false)},
                dispose:function(){
                    dead=true;
                    el.removeEventListener("scroll",scroll,false);
                    if(span.parentNode)span.parentNode.removeChild(span);
                    for(var i=0;i<rows.length;++i)rows[i]._news32=null;
                }
            };
        }
        function dispose(owner){
            if(owner._view32){owner._view32.dispose();owner._view32=null}
            untrack(owner);
        }
        n.Init=function(){
            dispose(this);
            var result=oldInit.apply(this,arguments);
            this._view32=view(this);
            return result;
        };
        n.addPane=function(){
            if(!this._view32)return oldAdd.apply(this,arguments);
            ++this.mStoryCount;
            if(this.IsShowing())this.mPaneAddedWhileNewsVisible=true;
            track(this,2);
            this._view32.invalidate();
        };
        n.showStories=function(){
            if(!this._view32 || !this.mStoryCount)return oldPaint.apply(this,arguments);
            this._view32.show();
        };
        n.Update=function(){
            var r=oldTick.apply(this,arguments);
            if(this._view32 && this.IsShowing())this._view32.update();
            return r;
        };
        n.Shutdown=function(){
            try{return oldEnd.apply(this,arguments)}finally{dispose(this)}
        };
        n@@G:3335978:586@@track(this,1)};
        t@@G:730397:273@@once(@@G:730670:84@@,@@G:730777:2007@@
    }
}());@@R@@@@LF@@
