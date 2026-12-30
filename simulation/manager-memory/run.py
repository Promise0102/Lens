import json,psutil,subprocess,time,os,statistics,sys
from pathlib import Path
root=Path(__file__).resolve().parent
stage=root/sys.argv[1]
assert stage.resolve().parent==root
mode=sys.argv[2] if len(sys.argv)>2 else 'catalog'
assert mode in ('catalog','editor','widgets','query')
log=stage/(mode+'.log')
env=os.environ.copy()
env['WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS']='--disable-background-networking --disable-component-update --disable-sync --no-proxy-server'
with log.open('wb') as f:
 p=subprocess.Popen([str(stage/'Fixture.exe'),mode],cwd=stage,creationflags=subprocess.CREATE_NO_WINDOW,env=env,stdout=f,stderr=subprocess.STDOUT)
 start=time.monotonic()
 samples=[]
 while p.poll()==None and time.monotonic()-start<52:
  time.sleep(.4)
  try:
   main=psutil.Process(p.pid)
   mem=[]
   for proc in [main]+main.children(recursive=True):
    try:
     m=proc.memory_full_info();mem.append((m.uss,m.private))
    except (psutil.NoSuchProcess,psutil.AccessDenied):pass
   if mem:samples.append([round(time.monotonic()-start,2),len(mem)]+[round(sum(c)/1048576,2) for c in zip(*mem)])
  except psutil.NoSuchProcess:pass
 if p.poll() is None:p.wait(5)
txt=log.read_text(encoding='utf8',errors='replace');print(txt[-850:])
assert p.returncode==0
anchor=int(next(l for l in txt.splitlines() if l.startswith('ready 1 ')).split()[-1])/1000
report={}
for name,a,b in [('visible',2,4.2),('minimized',17,22),('restored',26,28.8)]:
 vals=[s[1:] for s in samples if a<s[0]-anchor<b]
 report[name]=dict(zip(('processes','uss_MiB','commit_MiB'),[round(statistics.median(c),2)for c in zip(*vals)]))
print(report)
(stage/(mode+'.json')).write_text(json.dumps(dict(report=report,samples=samples,log=txt),indent=2),encoding='utf8')
