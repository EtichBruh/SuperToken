// Start the official Codex app server, never a model turn. Only call SuperToken.
import {spawn} from "node:child_process";
import {createInterface} from "node:readline";
import {resolve} from "node:path";
import {fileURLToPath} from "node:url";
import assert from "node:assert/strict";

const root = fileURLToPath(new URL('../', import.meta.url));
const p = spawn('codex', ['app-server', '--listen', 'stdio://'], {cwd:root, windowsHide:true,stdio:['pipe','pipe','ignore']});
const lines = createInterface({input:p.stdout})[Symbol.asyncIterator]();
let seq = 0;
const sample = {};
const send = fields => p.stdin.write(JSON.stringify({jsonrpc:'2.0',...fields})+'\n');
async function request(method,params) {
    const id=++seq;
    send({id,method,params});
    for (;;) {
        const {value,done}=await lines.next();
        if (done) throw Error('app-server closed during '+method);
        const msg=JSON.parse(value);
        if (msg.method && msg.id!=null) throw Error('unexpected client request '+msg.method);
        if (msg.id!==id) continue;
        if (msg.error) throw Error(method+' '+msg.error.message);
        return msg.result;
    }
}
const deadline=setTimeout(()=>{console.error('Timeout'); p.kill();process.exitCode=1;},45000);
try {
    await request('initialize',{clientInfo:{name:'supertoken_smoke',version:'1.0.0'},capabilities:{experimentalApi:true}});
    send({method:'initialized'});
    for (const demo of [false,true]) {
        const cwd=resolve(root,demo?'target/desktop-demo':'.');
        const {thread}=await request('thread/start',{cwd,ephemeral:true});
        const params={threadId:thread.id,server:'supertoken'};
        const list=await request('mcpServerStatus/list',{threadId:thread.id,serverName:params.server});
        const info=list.data.find(item=>item.name===params.server);
        assert.ok(info,'SuperToken registration missing');
        console.log('Registered tools:',Object.keys(info.tools).join(', '));
        const ui = info.tools.display._meta.ui;
        assert.equal(ui.preferredModelDisplayMode,'inline');
        const view=await request('mcpServer/resource/read',{threadId:thread.id,server:'supertoken',uri:ui.resourceUri});
        assert.ok(JSON.stringify(view).includes('ui/notifications/tool-result'));
        console.log('Loaded',ui.resourceUri);
        async function call(line,tool='st'){
            const reply=await request('mcpServer/tool/call',{...params,tool,arguments:{line}});
            const result=reply.result??reply;
            if (line === 'expand st_probe_7834') {
                const copies = JSON.stringify(reply).split('st_probe_7834').length - 1;
                console.log(tool, 'app-server payload copies:', copies, Object.keys(result));
                assert.equal(copies,1);
            }
            const text=result.content[0].text.trim();
            assert.ok(!result.isError,text);
            console.log(line,'=>',text.slice(0,200));
            return text;
        }
        const workspace=await call('workspace');
        assert.equal(resolve(workspace.replace(/^\\\\\?\\/,'')).toLowerCase(),cwd.toLowerCase());
        if (!demo) {
            for (const tool of ['st','display']) await call('expand st_probe_7834',tool);
            assert.match(await call('raw engine'), /pub struct Session/);
            await call('stats reset');
            await call('suggest 2');
            await call('read engine 1 1');
            const hint=await call('read engine 2 1');
            const id=hint.match(/accept (\d+) NAME/)?.[1];
            assert.ok(id,hint);
            await call('accept '+id+' engineview');
            assert.match(await call('engineview 1 1'), /vocabulary/);
            assert.match(await call('stats'), /3 requests .*tokens saved/);
            await call('suggest off');
            assert.match(await call('bind codefn match engine fn -- refresh'), /fn refresh/);
            assert.match(await call('batch\ncodefn resolve\nserverfn st'), /async fn st/);
            assert.match(await call('batch srcdiff testdiff vocabdiff'), /\[3 vocabdiff\]/);
        }
        if (process.argv.includes('--global')) {
            assert.match(await call('preview indexcheck'), /--check/);
            assert.equal(await call('last'), await call('log 1'));
            assert.equal(await call('stagefiles','display'), 'git add --');
        }
        if (demo) {
            assert.equal(await call('changed main player'),'Player.cs');
            sample.read = await call('read player 1 1');
            assert.match(sample.read,/int Level/);
            await call('capture result diff dev player');
            sample.diff = await call('result','display');
            assert.match(sample.diff,/int Level/);
            assert.match(await call('interface IPlayer','display'),/public interface IPlayer/);
        } else {
            assert.match(await call('expand Test — @about'), /SuperToken expands/);
            await call('session text term resolve');
            assert.match(await call('fill match engine @term'), /pub fn resolve/);
            assert.equal(await call('expand One @term\nTwo @term','display'),'One resolve\nTwo resolve');
            sample.text = await call('expand @about','display');
            sample.rust = await call('struct Player','display');
            assert.match(sample.rust,/pub struct Player/);
        }
    }
    if (process.argv.includes('--sample')) console.log(JSON.stringify(sample));
} finally {
    clearTimeout(deadline);
    p.stdin.end();
    setTimeout(()=>p.kill(),2000).unref();
}
