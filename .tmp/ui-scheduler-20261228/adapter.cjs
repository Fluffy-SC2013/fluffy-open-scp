/* In-memory source adapter for an independent replay. Never writes a package. */
const fs = require('node:fs'), path = require('node:path')
const core = fs.readFileSync(path.join(__dirname,'scheduler.js'),'ascii')
function swap(src,needle,replacement){
    if(src.split(needle).length!==2) throw Error('Expected one V2 anchor: '+needle)
    return src.replace(needle,()=>replacement)
}
function clock(ui){
    ui=swap(ui,'scrui.cAnimationManager=function(){this.mAnimations=[]}',
        'scrui.cAnimationManager=function(){this.mAnimations=[];this._clock=new ScpSchedule.Clock(this.mAnimations)}')
    ui=swap(ui,'for(var b=this.mAnimations.length,c=0;c<b;++c)this.mAnimations[c]&&this.mAnimations[c].Update(a)','this._clock.tick(a)')
    ui=swap(ui,'this.mAnimations.push(a),a.mPlayImmediately','this.mAnimations.push(a),this._clock.add(a),a.mPlayImmediately')
    ui=swap(ui,'this.mAnimations.splice(a,1),!0','this._clock.remove(a),this.mAnimations.splice(a,1),!0')
    ui=swap(ui,'this.mPlayState=scrui.cAnimation.kPlayStatePlaying;this.mPlayDirection=a;',
        'this.mPlayState=scrui.cAnimation.kPlayStatePlaying;this._scpClock&&this._scpClock.toggle(this,true);this.mPlayDirection=a;')
    ui=swap(ui,'this.mPlayState=scrui.cAnimation.kPlayStateStopped,this.PausesVisibility',
        'this.mPlayState=scrui.cAnimation.kPlayStateStopped,this._scpClock&&this._scpClock.toggle(this,false),this.PausesVisibility')
    return core+'\n'+ui
}
module.exports={core,clock,swap}
function branch(ui){
    const mark='this.mTextComponentsNeedUpdate=!0'
    if(ui.split(mark).length!==9||ui.split('a.mParentControl=this};').length!==4) throw Error('V2 tree contract changed')
    ui=ui.split(mark).join('this.mTextComponentsNeedUpdate=scpDirty(this.mParentControl)')
    ui=ui.split('a.mParentControl=this};').join('a.mParentControl=this;scpDirty(this)};')
    ui=swap(ui,'this.mIsVisible=a,this.mVisibilityPauseCount=0','this.mIsVisible=a,this.mVisibilityPauseCount=0,a&&(this._scpBranch=true,scpDirty(this.mParentControl))')
    ui=swap(ui,'if(this.mIsVisible&&this.mChildren)for(var b=this.mChildren.length,c=0;c<b;++c)this.mChildren[c].Update(a)',
        'if(this._scpBranch!==false)scpVisit(this,a)')
    return fs.readFileSync(path.join(__dirname,'branch.js'),'ascii')+'\n'+ui
}
module.exports.branch=branch
