"""Fill a new build folder with the finished outside libraries of the old one. Nothing of ours is taken along."""
import os,subprocess,sys,time
old,new=sys.argv[1:3]; t=time.time()
ours={'guard','agent-engine','app-directory','workspace-core','orbs-runtime','mcp-server','local-brain-server','voice','macos-bridge','crew-core','hover-core'}
os.makedirs(new,exist_ok=False)
for f in ('.cargo-lock',):
    open(os.path.join(new,f),'w').close()
hashes=set(); n=0
def clone(names,src,dst,flag):
    global n
    os.makedirs(dst,exist_ok=True)
    for i in range(0,len(names),400):
        subprocess.run(['/bin/cp',flag,'-p',*[os.path.join(src,x) for x in names[i:i+400]],dst+'/'],check=True)
    n+=len(names)
fp=[d for d in os.listdir(old+'/.fingerprint') if d.rsplit('-',1)[0] not in ours]
hashes={d.rsplit('-',1)[1] for d in fp}
clone(fp,old+'/.fingerprint',new+'/.fingerprint','-Rc')
b=[d for d in os.listdir(old+'/build') if d.rsplit('-',1)[0] not in ours]
clone(b,old+'/build',new+'/build','-Rc')
d=[f for f in os.listdir(old+'/deps') if '-' in f and f.rsplit('-',1)[1].split('.')[0] in hashes]
clone(d,old+'/deps',new+'/deps','-c')
print(f'{len(fp)} records, {len(b)} build folders, {len(d)} library files, {time.time()-t:.0f}s')
