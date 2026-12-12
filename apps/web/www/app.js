import init, { WebGame, WebAudio, WebAssets } from './pkg/lemmings_web.js';
import { FramePump } from './host.js';
import { AudioHost } from './audio.js';
import { GameInput, readFiles } from './controls.js';
import { loadBundled } from './bundled.js';
import { HdCanvas } from './hd.js';
import { HdLoader } from './hd-loader.js';
import { ProgressiveHdLoader } from './progressive-hd.js';
import { DownloadProgress, readDownload } from './download.js';
import { FrameFeedback } from './frame-feedback.js';
import { WebRenderer } from './renderer.js';

const canvas = document.querySelector('#game');
let renderer;
const rendererStatus = document.querySelector('#renderer-status');
function rendererChanged() {
    if (!renderer) return;
    rendererStatus.textContent = renderer.kind === 'webgpu' ? 'WebGPU' : 'Canvas2D';
    rendererStatus.title = renderer.reason;
    if (game) { feedback.reset(); needsDraw = true; queueMicrotask(() => draw()); }
}
const status = document.querySelector('#status');
const stageName = document.querySelector('#stage-name');
const scene = document.querySelector('#scene');
const pause = document.querySelector('#pause');
const restart = document.querySelector('#restart');
const proceed = document.querySelector('#continue');
const population = document.querySelector('#population');
const files = document.querySelector('#files');
const level = document.querySelector('#level');
const difficulty = document.querySelector('#difficulty');
const openLevel = document.querySelector('#open-level');
const errorText = document.querySelector('#error');
const source = document.querySelector('#source');
const presentation=document.querySelector('#presentation');
const fullscreen=document.querySelector('#fullscreen');
const downloadUI=new DownloadProgress(document.querySelector('#download'));
const streamed=Boolean(document.querySelector('meta[name="game-hd-stream"]'));
let retryDownload=()=>location.reload();
let hd;const hdLoader=streamed?new ProgressiveHdLoader({onProgress:event=>downloadUI.update(event,event.phase==='background'?()=>queueNext():()=>retryDownload())}):new HdLoader();
let hdScope=null,hdPlan=null;let hdPending=false;let hdMode=false;let backgroundTimer=null;
function currentPlan(){return streamed?game.hd_download_plan(false):null;}
function queueNext(){
    clearTimeout(backgroundTimer);hdLoader.cancelBackground?.();
    const connection=navigator.connection;
    if(!hdMode&&downloadUI.root.dataset.phase==='background')downloadUI.root.hidden=true;
    if(!streamed||!hdMode||loading||document.hidden||connection?.saveData||['slow-2g','2g'].includes(connection?.effectiveType))return;
    backgroundTimer=setTimeout(()=>{backgroundTimer=null;void hdLoader.prefetch(game);},250);
}
function screenSize(){canvas.classList.toggle('hd',hdMode);canvas.width=hdMode?1920:320;canvas.height=hdMode?1080:200;canvas.style.setProperty('--aspect',String(canvas.width/canvas.height));renderer?.resize(canvas.width,canvas.height);renderer?.surface.style.setProperty('--aspect',String(canvas.width/canvas.height));}
function syncPresentation(){
    const mode=hdMode?'hd':'original';
    presentation.value=mode;
    presentation.dataset.mode=mode;
    presentation.setAttribute('aria-pressed',String(hdMode));
    presentation.title=hdMode?'HD 화면 · 클릭하여 원본 전환':'원본 화면 · 클릭하여 HD 전환';
    presentation.setAttribute('aria-label',hdMode?'화면 전환: 현재 HD, 클릭하여 원본으로 전환':'화면 전환: 현재 원본, 클릭하여 HD로 전환');
}
let audio;
let audioHeld=false;
let game;
let pump;
let input;
let request = null;
let loading = true;
let exited = false;
let observer = null;
let presentations = 0;
let needsDraw = false;
const feedback=new FrameFeedback(document,()=>({
    version:document.querySelector('meta[name="game-version"]')?.content||'development',platform:'Web',
    level:game?.original()?`${game.difficulty()} ${game.level()}`:`practice ${scene.value}`,
    presentation:hdMode?'HD':'original',viewport:`${canvas.clientWidth}x${canvas.clientHeight} CSS px @${devicePixelRatio}`,
    runtime:`${navigator.userAgent}; renderer=${renderer?.kind}; ${renderer?.reason || ''}`,
}));
function notify(type, detail = {}) { if (observer) observer(type, game, detail); }
const tickObserver = phase => notify(phase);
function newPump() { return new FramePump(game,64,observer ? tickObserver : null); }
// Optional developer observation. It has no UI and sends no data anywhere.
export function observe(listener) {
    if (listener !== null && typeof listener !== 'function') throw new Error('invalid observer');
    observer=listener;
    if (pump) pump.observer=listener ? tickObserver : null;
    if (listener && game) notify('attach');
    return () => { if (observer===listener) {observer=null;if(pump)pump.observer=null;} };
}
function invoke(op,args,fn) { needsDraw=true;notify('input',{op,args});return fn(); }
const inputGame={
    key:(...args)=>invoke('Key',[args[0],Number(args[1])],()=>game.key(...args)),
    pointer:(...args)=>invoke(hdMode?'HdPointer':'Pointer',args,()=>hdMode?game.hd_pointer(...args):game.pointer(...args)),
    release_input:()=>invoke('Release',[],()=>game.release_input()),
};
for (let n = 1; n <= 30; n++) level.add(new Option(String(n).padStart(2,'0'), n));

function stop() {
    if (request !== null) cancelAnimationFrame(request);
    request = null;
}
function recover(error) {
    errorText.textContent = `불러오기 실패: ${String(error)} 현재 게임에서 계속할 수 있습니다.`;
}
function fail(error) {
    feedback.setActive(false);
    stop();
    audio?.mute();
    console.error(error);
    status.textContent = '시작 실패';
    errorText.textContent = '게임을 준비하지 못했습니다. 연결 상태와 게임 파일을 확인하고 다시 시도해주세요.';
    for (const control of document.querySelectorAll('button,select,input')) if(control.id!=='download-retry')control.disabled = true;
    if(!input)downloadUI.update({...downloadUI.event,phase:'foreground',status:'error'},()=>location.reload());
}
function draw() {
    presentations++;
    needsDraw=false;
    if(!hdPending)renderer.draw(game,hdMode,hd);
    const phaseCode = game.completion_phase();
    const finished = phaseCode !== 0;
    const won = phaseCode === 1;
    const paused = game.paused();
    feedback.setActive(!loading&&!document.hidden&&!finished&&!paused&&!exited);
    if(!hdPending)feedback.present();
    audioHeld=loading||finished||exited;
    audio?.service();
    audio?.hold(document.hidden||audioHeld);
    pause.textContent = exited ? '게임으로 돌아가기' : paused ? '계속하기' : '멈추기';
    pause.disabled = loading || hdPending || finished;
    restart.disabled = loading;
    syncPresentation();
    presentation.disabled=loading;
    fullscreen.disabled=loading;
    scene.disabled = files.disabled = loading;
    openLevel.disabled = loading || !game.original();
    level.disabled = difficulty.disabled = loading;
    proceed.hidden = !finished;
    proceed.disabled = loading || !game.can_continue();
    proceed.textContent = won ? game.can_continue() ? '다음 레벨' : '마지막 레벨 완료' : '다시 도전';
    status.textContent = loading ? '파일을 읽는 중…' : exited ? '게임 중단' : finished ? (won ? '구출 완료' : '다시 도전') : paused ? '일시 정지' : '진행 중';
    population.textContent = `활동 중 ${game.alive()} · 구출 ${game.saved()}`;
    const rank = game.difficulty();
    const title = game.title().trim();
    const label = game.original()
        ? (title || `${rank[0].toUpperCase()+rank.slice(1)} ${String(game.level()).padStart(2,'0')}`)
        : (scene.selectedOptions?.[0]?.textContent || title || '연습 장면');
    stageName.textContent = label;
    stageName.title = label;
    source.textContent = game.original() ? `원본 파일 · ${rank[0].toUpperCase()+rank.slice(1)} ${String(game.level()).padStart(2,'0')}` : '직접 만든 자산으로 기술과 구출을 연습합니다.';
    if(!hdPending)notify('present',{canvas:renderer.surface});
    if (finished || exited) stop();
    return !finished && !exited;
}
function schedule() {
    if (request === null && !document.hidden && !exited) request = requestAnimationFrame(frame);
}
function frame(timestamp) {
    request = null;
    try {
        if (document.hidden || loading || hdPending) { pump.suspend(); return; }
        const nowUs = Math.floor(timestamp * 1000);
        if (pump.lastUs !== null && (nowUs < pump.lastUs || nowUs - pump.lastUs > 3_600_000_000)) {
            pump.suspend();
        }
        if(feedback.enabled)feedback.frame(performance.now());
        const ticks = pump.frame(timestamp);
        // Inputs and replacements already draw synchronously. Between admitted
        // ticks the pixels and UI are unchanged; still service real-time audio.
        if (ticks || needsDraw) { if (draw()) schedule(); }
        else { audio?.service(); schedule(); }
    } catch (error) { fail(error); }
}
function replaced(reason) {
    feedback.reset();
    clearTimeout(backgroundTimer);hdLoader.cancelBackground?.();
    hd?.invalidate();
    renderer.invalidate();
    notify('reset',{reason});
    input.release();
    exited = false;
    errorText.textContent = '';
    if (game.original()) { difficulty.value = game.difficulty(); level.value = game.level(); scene.value = ''; }
    pump = newPump();
    stop();
    if(hdMode && (hdScope!==game.hd_scope()||hdPlan!==currentPlan()))void prepareLevelHd();
    else {draw();schedule();queueNext();}
}
async function prepareLevelHd(){
    loading=true;hdPending=true;stop();draw();retryDownload=()=>void prepareLevelHd();
    try{await hdLoader.load(game);hd=new HdCanvas(game);hdScope=game.hd_scope();hdPlan=currentPlan();errorText.textContent='';}
    catch(error){
        if(streamed){loading=false;errorText.textContent='레벨 리소스를 준비하지 못했습니다. 다시 시도하거나 원본 화면으로 전환할 수 있습니다.';draw();return;}
        hdMode=false;syncPresentation();screenSize();recover(error);
    }
    hdPending=false;loading=false;pump.suspend();draw();schedule();queueNext();
}
function action(name) {
    if(name==='restart-level'){game.restart_level();replaced('restart');return;}
    if (name === 'exit') { exited = true; input.release(); pump.suspend(); stop(); }
    else if ((name === 'restart' || name === 'continue') && game.transition(name)) replaced(name);
}
function attempt(fn) {
    const before = presentations;
    try { fn(); if (presentations === before) draw(); } catch (error) { recover(error); draw(); }
}
pause.addEventListener('click', () => attempt(() => {
    if (exited) { exited = false; pump.suspend(); schedule(); }
    else {const command=game.paused() ? 'Resume' : 'Pause';invoke(command,[0],()=>game.command(command,0));}
}));
restart.addEventListener('click', () => attempt(() => { game.restart_level(); replaced('restart'); }));
proceed.addEventListener('click', () => attempt(() => action('continue')));
scene.addEventListener('change', () => attempt(() => { game.reset(scene.value, 'reference'); replaced('synthetic'); }));
const openSelectedLevel = () => attempt(() => { game.start_level_rank(difficulty.value, Number(level.value)); replaced('level'); });
openLevel.addEventListener('click', openSelectedLevel);
difficulty.addEventListener('change', () => { if (game?.original() && !loading) openSelectedLevel(); });
level.addEventListener('change', () => { if (game?.original() && !loading) openSelectedLevel(); });
files.addEventListener('change', async () => {
    if (!files.files.length || loading) return;
    loading = true;
    input.release();
    draw();
    let bank;
    try {
        bank = await readFiles(Array.from(files.files));
        game.load_original_rank(bank, difficulty.value, Number(level.value));
        replaced('load');
    } catch (error) { recover(error); }
    finally { bank?.free(); if(!hdPending)loading = false; files.value = ''; draw(); }
});
document.addEventListener('visibilitychange', () => {
    if (!input) return;
    feedback.setActive(false);
    input.release(); pump.suspend(); stop();
    audio?.hold(document.hidden||audioHeld);
    if(document.hidden){clearTimeout(backgroundTimer);hdLoader.cancelBackground?.();}else queueNext();
    if (!document.hidden && draw()) schedule();
});

async function switchPresentation(requested){
    if(!game||loading)return;
    if(requested===hdMode&&!hdPending){syncPresentation();return;}
    input.release();loading=true;draw();
    clearTimeout(backgroundTimer);hdLoader.cancelBackground?.();
    retryDownload=()=>void switchPresentation(true);
    try {
        if(requested&&(!hd||hdScope!==game.hd_scope()||hdPlan!==currentPlan())){
            await hdLoader.load(game);hd=new HdCanvas(game);hdScope=game.hd_scope();hdPlan=currentPlan();
        }
        hdMode=requested;if(!requested)hdPending=false;renderer.invalidate();screenSize();feedback.reset();errorText.textContent='';
    } catch(error){syncPresentation();recover(error);}
    finally {loading=false;syncPresentation();pump.suspend();draw();schedule();queueNext();canvas.focus({preventScroll:true});}
}
presentation.addEventListener('click',()=>void switchPresentation(!hdMode));
presentation.addEventListener('change',()=>void switchPresentation(presentation.value==='hd'));
fullscreen.addEventListener('click',()=>{
    const screen=canvas.parentElement;
    const fn=document.fullscreenElement?document.exitFullscreen?.bind(document):screen.requestFullscreen?.bind(screen);
    if(!fn){recover(new Error('이 브라우저는 전체화면을 지원하지 않습니다.'));return;}
    Promise.resolve(fn()).catch(recover);
});
document.addEventListener('fullscreenchange',()=>{
    feedback.reset();
    const screen=canvas.parentElement;
    if(document.fullscreenElement===screen)screen.prepend(downloadUI.root);
    else screen.before(downloadUI.root);
});
try {
    renderer = await WebRenderer.create(canvas, {
        preference:new URLSearchParams(location.search).get('renderer') || 'auto',
        onChange:rendererChanged,
    });
    rendererChanged();
    downloadUI.update({phase:'foreground',label:'게임 엔진 준비',status:'loading',loaded:0,total:null});
    const wasmResponse=await fetch('./pkg/lemmings_web_bg.wasm');
    const length=wasmResponse.headers.get('content-encoding')?null:Number(wasmResponse.headers.get('content-length'))||null;
    const wasm=await readDownload(wasmResponse,16*1024*1024,loaded=>downloadUI.update({phase:'foreground',label:'게임 엔진 준비',status:'loading',loaded,total:length}));
    await init({module_or_path:wasm});
    game = new WebGame(scene.value, 'reference');
    const bundled = await loadBundled(WebAssets, fetch, Boolean(document.querySelector('meta[name="game-data"]')),event=>downloadUI.update(event));
    if (bundled) {
        try { game.load_original_rank(bundled, 'fun', 1); } finally { bundled.free(); }
        difficulty.value = 'fun'; level.value = '1'; scene.value = '';
        document.querySelector('#asset-help').textContent = '원본 그래픽·120개 레벨·음원이 준비되어 있습니다. 난이도와 레벨을 골라 플레이하세요. 다른 파일을 직접 선택할 수도 있습니다.';
    }
    pump = newPump();
    if(document.querySelector('meta[name="game-presentation"][content="hd"]')) {
        await hdLoader.load(game);
        hd=new HdCanvas(game);hdScope=game.hd_scope();hdPlan=currentPlan();hdMode=true;
        syncPresentation();screenSize();
    }
    const sound=document.querySelector('#sound'),volume=document.querySelector('#volume'),audioStatus=document.querySelector('#audio-status');
    const audioSupported=typeof globalThis.AudioContext==='function';
    audio=new AudioHost(()=>game,WebAudio,({state,volume,muted,error})=>{
        if(!audioSupported){sound.disabled=true;audioStatus.textContent='이 브라우저에서는 소리를 사용할 수 없습니다. 게임은 계속할 수 있습니다.';return;}
        sound.disabled=state==='starting';sound.textContent=muted?'소리 켜기':'음소거';
        audioStatus.textContent=state==='on'?`소리 켜짐 · ${volume}%`:state==='held'?'소리 일시 중지':state==='starting'?'소리를 준비하는 중…':state==='error'?(error.includes('ADLIB.DAT')?'ADLIB.DAT 파일을 함께 선택한 후 소리를 켜주세요.':'소리를 재생하지 못했습니다. 소리 켜기로 다시 시도해주세요.'):'소리는 버튼을 눌러 켤 수 있습니다.';
    },()=>!audioHeld&&!document.hidden);
    const musicMode=document.querySelector('#music-mode'),musicFile=document.querySelector('#music-file'),musicStatus=document.querySelector('#music-status'),musicRetry=document.querySelector('#music-retry'),musicClear=document.querySelector('#music-clear'),musicProgress=document.querySelector('#music-progress');
    const musicVolume=document.querySelector('#music-volume'),effectsVolume=document.querySelector('#effects-volume');
    const musicChanged=({state,name,error})=>{
        const labels={empty:'MP3를 선택해주세요. 한 곡을 반복 재생합니다.',loading:'음악을 준비하고 있습니다…',ready:'음악 준비 완료 · 게임 음악이 시작되면 재생합니다.',playing:'반복 재생 중',paused:'음악 대기 중',blocked:'음악 재생 버튼을 눌러주세요.',error:error||'이 MP3를 재생하지 못했습니다. 다른 파일을 선택해주세요.'};
        musicStatus.textContent=musicMode.value==='original'?'원본 음악을 재생합니다.':musicMode.value==='off'?'배경 음악을 껐습니다. 효과음은 계속 재생합니다.':(name?name+' · ':'')+labels[state];
        musicProgress.hidden=musicMode.value!=='custom'||state!=='loading';
        musicRetry.hidden=musicMode.value!=='custom'||!['blocked','error','ready','paused'].includes(state)||!name;
        musicClear.hidden=!name;
    };
    audio.music.changed=musicChanged;
    const updateMusic=()=>musicChanged({state:audio.music.state,name:audio.music.name,error:audio.music.error});
    musicMode.addEventListener('change',()=>{audio.setMusicMode(musicMode.value);updateMusic();});
    musicFile.addEventListener('change',()=>{
        if(!musicFile.files.length)return;
        try {audio.music.choose(musicFile.files[0]);musicMode.value='custom';audio.setMusicMode('custom');updateMusic();}
        catch(error){musicStatus.textContent=String(error.message||error);}
        finally{musicFile.value='';}
    });
    musicClear.addEventListener('click',()=>{audio.music.dispose();musicMode.value='original';audio.setMusicMode('original');updateMusic();});
    musicRetry.addEventListener('click',()=>{if(audio.muted)void audio.activate();audio.music.retry();});
    const mixChanged=()=>{
        audio.setMix(Number(musicVolume.value),Number(effectsVolume.value));
        document.querySelector('#music-volume-value').textContent=musicVolume.value+'%';document.querySelector('#effects-volume-value').textContent=effectsVolume.value+'%';
    };
    musicVolume.addEventListener('input',mixChanged);effectsVolume.addEventListener('input',mixChanged);
    for(const element of [musicMode,musicFile,musicVolume,effectsVolume])element.disabled=!audioSupported;
    const toggleSound=()=>{if(!audioSupported)return;if(audio.muted)void audio.activate();else audio.mute();};
    sound.addEventListener('click',toggleSound);
    canvas.addEventListener('keydown',event=>{
        if(event.isComposing||event.ctrlKey||event.altKey||event.metaKey||!['KeyS','PageUp','PageDown'].includes(event.code))return;
        event.preventDefault();if(event.repeat)return;
        if(event.code==='KeyS')toggleSound();else {volume.value=Math.max(0,Math.min(100,Number(volume.value)+(event.code==='PageUp'?10:-10)));audio.setVolume(Number(volume.value));}
    });
    volume.addEventListener('input',()=>audio.setVolume(Number(volume.value)));
    audio.setVolume(Number(volume.value));
    window.addEventListener('pagehide',()=>void audio.dispose());
    window.addEventListener('pagehide',()=>{clearTimeout(backgroundTimer);hdLoader.cancel?.();});
    window.addEventListener('pagehide',event=>{if(!event.persisted)renderer.dispose();});
    loading=false;
    input = new GameInput(canvas, () => inputGame, action, draw, recover, () => !loading && !hdPending && !exited);
    draw(); schedule();queueNext();
} catch (error) { fail(error); }
