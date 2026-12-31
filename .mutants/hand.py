# Undoes each listed fix (whole, then hunk by hunk when that doesn't compile) and runs its own tests.
import re,subprocess,sys,time
FLAKY=set(); shard,shards=int(sys.argv[1]),int(sys.argv[2]); start=time.time(); LIMIT=5*3600
def run(cmd,inp=None,timeout=1500):
    try:
        p=subprocess.run(cmd,capture_output=True,text=True,errors='replace',input=inp,timeout=timeout); return p.returncode,p.stdout+p.stderr
    except subprocess.TimeoutExpired as e: return 124,(e.stdout or b'').decode(errors='replace') if isinstance(e.stdout,bytes) else ''
def test(names):
    code,out=run(['cargo','test','--manifest-path','src-tauri/Cargo.toml','--lib','--']+names)
    if 'could not compile' in out: return 'nocompile',[]
    failed=sorted(set(re.findall(r'^test (\S+) \.\.\. FAILED',out,re.M)))
    ran=len(re.findall(r'^test \S+ \.\.\. (?:ok|FAILED)',out,re.M))
    if code==124: return 'timeout',failed
    failed=[f for f in failed if f not in FLAKY]
    if failed: return 'caught',failed
    return ('survived' if ran else 'notests'),[]
def apply(patch):
    return run(['git','apply','-R','--recount','-'],patch)[0]==0
def reset(): run(['git','checkout','--','src-tauri','crates','src','.cargo'])
def say(*a): print('RESULT\t'+'\t'.join(a),flush=True)
blocks=[]
for b in re.split(r'(?m)^@@@ ',open('.mutants/hand.txt').read())[1:]:
    head,body=b.split('\n',1); h,label,path,tests=head.split('|'); old,new=re.split(r'(?m)^=>\n',body,maxsplit=1); blocks.append((h,label,path,tests.split(','),old,new))
blocks=blocks[shard::shards]
base,failed=test(sorted({t for b in blocks for t in b[3]})); say('BASE',base,','.join(failed)); FLAKY=set(failed)
for h,label,path,tests,old,new in blocks:
    if time.time()-start>LIMIT: say(h,label,'notrun'); continue
    s=open(path).read(); assert s.count(old)==1,(h,label)
    open(path,'w').write(s.replace(old,new)); v,failed=test(tests); reset(); say(h,label,v,','.join(failed))
