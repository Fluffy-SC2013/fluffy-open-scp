
;(function(){
    var P=simcity.cToolPaletteUIHandler;
    if(!P||!scrui.IsClientAttached())return;
    var proto=P.prototype,revision=0,evt=proto.HandleGameEvent,msg=proto.HandleUIMessage;
    proto.HandleGameEvent=function(){++revision;return evt.apply(this,arguments);};
    proto.HandleUIMessage=function(a){
        if(a===scrui.kMsgTypeButtonClicked)++revision;
        return msg.apply(this,arguments);
    };
    function read(q,done,snap){
        var i,small=[],out=[],mgr=scrui.gUIManager.mRequestManager;
        if(!snap||snap.rev!==revision||!mgr||!mgr.mUseClientCallback||
            mgr._scpCmd2!==snap.cmd||!scrui._scpIndex2)return scrui.RequestGameData(q,done);
        for(i=0;i<q.length;i+=2){
            if(!snap.byPath[q[i+1]])return scrui.RequestGameData(q,done);
            small.push(q[i]);out[i+1]=snap.byPath[q[i+1]];
        }
        return scrui.RequestGameData(small,function(rows){
            if(revision!==snap.rev||mgr._scpCmd2!==snap.cmd)return scrui.RequestGameData(q,done);
            for(var k=0;k<rows.length;++k)out[2*k]=rows[k];
            done(out);
        });
    }
    @@G:739915:80@@,rev=++revision@@G:739995:369@@var mgr=scrui.gUIManager.mRequestManager,paths=e,snap=mgr&&mgr.mUseClientCallback?{rev:rev,cmd:mgr._scpCmd2,byPath:{}}:null;
 scrui.RequestGameData(e,function(e){if(snap)for(var idx=0;idx<paths.length;++idx)snap.byPath[paths[idx]]=e[idx];c.mToolButtons=Array(d);@@G:740425:563@@@@G:740989:505@@@@G:741495:560@@@@G:742056:509@@@@G:742566:547@@@@G:743114:374@@snap@@G:743488:145@@@@G:743634:186@@
    @@G:712319:77@@scpSnap){if(!scpSnap||!scpSnap.byPath){++revision;scpSnap=null;}@@G:712398:293@@read@@G:712712:115@@@@G:712828:505@@@@G:713334:516@@@@G:713851:505@@@@G:714357:566@@@@G:714924:504@@@@G:715429:567@@@@G:715997:218@@,scpSnap)}};
}());
