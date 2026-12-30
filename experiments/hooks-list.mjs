// Read hook discovery from a fresh local Codex app-server without starting a turn.
import {spawn} from "node:child_process";
import {createInterface} from "node:readline";
const p=spawn('codex',['app-server','--listen','stdio://'],{stdio:['pipe','pipe','ignore'],windowsHide:true});
const send=fields=>p.stdin.write(JSON.stringify({jsonrpc:'2.0',...fields})+'\n');
const timer=setTimeout(()=>{p.kill();process.exitCode=1;},20000);
send({id:1,method:'initialize',params:{clientInfo:{name:'st_hooks',version:'1.0'},capabilities:{experimentalApi:true}}});
try{
  for await (const line of createInterface({input:p.stdout})){
    const msg=JSON.parse(line);
    if(msg.error)throw Error(msg.error.message);
    if(msg.id===1){
      send({method:'initialized'});
      send({id:2,method:'hooks/list',params:{cwds:[process.cwd()]}});
    }
    if(msg.id===2){
      const hooks=msg.result.data.flatMap(x=>x.hooks).filter(h=>h.pluginId?.startsWith('supertoken-hooks@'));
      console.log(hooks.map(({eventName,trustStatus,enabled,command,sourcePath})=>({eventName,trustStatus,enabled,command,sourcePath})));
      if(hooks.length!==2 || !['preToolUse','sessionStart'].every(name=>hooks.some(h=>h.eventName===name))) {
        console.log(msg.result.data.flatMap(x=>x.errors??[]).filter(x=>x.path.includes("supertoken")));
        process.exitCode=1;
      }
      break;
    }
  }
}finally{
  clearTimeout(timer);
  p.stdin.end();
  setTimeout(()=>p.kill(),1000).unref();
}
