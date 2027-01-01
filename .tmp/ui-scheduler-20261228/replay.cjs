// Reproducible replay, independent of the active installation.
const path = require('node:path'),fs = require('node:fs')
const {spawnSync} = require('node:child_process')
const work = path.resolve(__dirname,'../../tmp/ui-scheduler-20261228')
const tests = ['lifecycle','motion','tree','hud']
if(process.argv.includes('--measure'))tests.push('combined','memory')
for(const name of tests){
    const r=spawnSync(process.execPath,['--expose-gc',path.join(work,name+'.cjs')],{
        cwd:work,env:{...process.env,TEMP:work,TMP:work},windowsHide:true,encoding:'utf8'
    })
    fs.writeFileSync(path.join(work,name+'.log'),[r.stdout,r.stderr].join(''))
    if(r.error)throw r.error
    if(r.status!==0)throw Error('Failed: '+name+' (see '+work+'/'+name+'.log)')
    console.log(name+' passed')
}
