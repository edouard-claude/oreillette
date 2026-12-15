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
