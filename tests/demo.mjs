import {spawnSync} from 'node:child_process'
import assert from 'node:assert/strict'
const bin=process.cwd()+'/target/Oreillette.app/Contents/MacOS/oreillette'
function call(name,args={}){
 let r=spawnSync(bin,['demo-mcp'],{input:JSON.stringify({jsonrpc:'2.0',id:1,method:'tools/call',params:{name,arguments:args}})+'\n',encoding:'utf8',timeout:30000})
 let obj=JSON.parse(JSON.parse(r.stdout).result.content[0].text)
 console.log(name,obj);return obj
}
assert.equal(call('start',{title:'Test',consent_confirmed:false}).error,'consent_required')
let {session_id,language}=call('start',{title:'Test',consent_confirmed:true})
assert(session_id)
try{
 assert.equal(language,(process.env.OREILLETTE_LANGUAGE ?? "auto").trim().toLowerCase())
 assert.equal(call("status").language,language)
 let first=call('wait_next',{session_id,cursor:0,timeout_s:5})
 assert.equal(first.cursor,1)
 assert.equal(call('status').cursor,1)
 let second=call('wait_next',{session_id,cursor:first.cursor,timeout_s:12})
 assert.equal(second.cursor,2)
}finally{call('stop',{session_id})}
assert.equal(call('read',{session_id,from_cursor:1}).segments[0].id,2)

// A client-driven coaching session requires neither a provider nor an API key.
const client=call('start',{title:'Client',consent_confirmed:true,coach:'client',brief:'Budget'})
assert.equal(client.coach.mode,'client')
const sid={session_id:client.session_id}
try{
 const first=call('wait_next',{...sid,cursor:0})
 assert.equal(first.cursor,1)
 const hint={...sid,cursor:first.cursor,text:'Qui valide le budget ?'}
 assert(call('show_hint',{...hint,text:'Non'}).error)
 assert(call('show_hint',hint).accepted)
 await new Promise(resolve=>setTimeout(resolve,350))
 assert.equal(call("status").coach.visible,true)
 assert(call('show_hint',hint).error)
 const second=call('wait_next',{...sid,cursor:first.cursor})
 assert.equal(second.segments[0].speaker,'me')
 assert.equal(second.cursor,2)
 assert(call('show_hint',hint).error)
 const tick=call('wait_next',{...sid,cursor:second.cursor})
 assert.equal(tick.cursor,2)
 assert.deepEqual(tick.segments,[])
 assert(tick.elapsed_s-second.elapsed_s>=4.9 && tick.elapsed_s-second.elapsed_s<6)
 assert.equal(tick.coach.accepted,1)
}finally{call('stop',sid)}

const late=call('start',{title:'Late',consent_confirmed:true,coach:'client'})
const session={session_id:late.session_id}
try {
 const first=call('wait_next',{...session,cursor:0})
 await new Promise(resolve=>setTimeout(resolve,3500))
 const hint={...session,cursor:first.cursor,text:'Qui valide le budget ?'}
 const update=call('show_hint',hint)
 assert.equal(update.accepted,false)
 assert.equal(update.reason,'new_speech')
 assert.equal(update.segments.length,1)
 assert.equal(update.segments[0].id,2)
 assert.equal(update.next.arguments.cursor,2)
 assert.equal(call('status').coach.visible,false)
 assert.equal(call('show_hint',{...hint,cursor:update.cursor}).accepted,true)
 await new Promise(resolve=>setTimeout(resolve,350))
 assert.equal(call('status').coach.visible,true)
}finally{call('stop',session)}
