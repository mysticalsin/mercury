"""Build tests once, then run the test binaries side by side. Usage: fast.py [cargo args]"""
import json,os,re,subprocess,sys,time
from concurrent.futures import ThreadPoolExecutor
root=os.getcwd(); t=time.time()
env=dict(os.environ,MERCURY_KEYCHAIN="off",MERCURY_STATE_DIR=root+"/target/state",HOVER_DATA_DIR=root+"/target/hover")
b=subprocess.run(["cargo","test","--offline","-j",os.environ.get("JOBS","6"),"--no-run","--message-format","json-render-diagnostics",*sys.argv[1:]],stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
if b.returncode:
    print("BUILD FAILED\n",b.stderr[-9000:]); sys.exit(1)
print("built %.0fs"%(time.time()-t),flush=True)
exes=[]
for l in b.stdout.splitlines():
    try: m=json.loads(l)
    except ValueError: continue
    if m.get("executable") and m.get("profile",{}).get("test"): exes.append((m["executable"],os.path.dirname(m["manifest_path"])))
def run(x):
    exe,d=x; s=time.time()
    a=[exe,"--test-threads","4"]
    # These need the 78 MB Whisper file, which is not on this Mac. They are reported, never counted as passed.
    if not os.path.exists(root+"/target/tmp/speech-models/ggml-tiny.en.bin"):
        if "voice_http" in exe: a+=["--skip","a_clip_a_dictation_and_a_meeting"]
        if os.path.basename(exe).startswith("recognition-"): print("SKIPPED without speech model:",os.path.basename(exe),flush=True); return exe,0,"",0
    try: p=subprocess.run(a,cwd=d,env=dict(env,CARGO_MANIFEST_DIR=d),stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True,errors="replace",timeout=120); return exe,p.returncode,p.stdout,time.time()-s
    except subprocess.TimeoutExpired as e: return exe,"TIMEOUT",(e.stdout or b"").decode(errors="replace"),time.time()-s
tot=[0,0,0]; bad=0
with ThreadPoolExecutor(int(os.environ.get("PAR","4"))) as ex:
    for exe,rc,out,s in ex.map(run,exes):
        for m in re.finditer(r"^test result: .*?(\d+) passed; (\d+) failed; (\d+) ignored",out,re.M):
            for i in range(3): tot[i]+=int(m[i+1])
        if rc!=0 or s>30: print(os.path.basename(exe),rc,"%.0fs"%s,flush=True)
        if rc!=0:
            bad+=1; i=out.find("failures:"); print(out[i:i+6000] if i>=0 else out[-1500:])
print("binaries %d, failed %d; %d passed, %d failed, %d ignored; %.0fs"%(len(exes),bad,*tot,time.time()-t)); sys.exit(bool(bad))
