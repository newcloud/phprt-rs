#!/usr/bin/env python3
# 用法：tests/ci/sched-check.py <批次目录>/steps.tsv ...
# 用实际日志交叉检查调度：每个 dep 节点日志里引用的其他 opt 前缀（-L/-I/PKG_CONFIG_PATH），
# 对应节点必须在它开始前完成。
import re,sys,glob,os
for S in sys.argv[1:]:
    d=os.path.dirname(S); start={}; end={}
    for line in open(S).read().splitlines()[1:]:
        f=line.split('\t'); t=f[0]; s=float(f[2]); w=float(f[3])
        start[t]=min(start.get(t,1e9),s); end[t]=max(end.get(t,0),s+w)
    def tag_of(log):
        m=re.match(r'dep-(.+)-(shared|static)-([0-9a-f]{8})\.log',os.path.basename(log))
        if not m: return None,None
        nv,var,i=m.groups()
        for t in start:
            tv=re.match(r'\[deps\] (\S+)(?: \((\S+)\))? (\S+) \((\w+)\)',t)
            if tv and tv.group(4)==var and nv in (f"{tv.group(1)}-{tv.group(3)}",f"{tv.group(2)}-{tv.group(3)}"): return t,i
        return None,i
    logs=glob.glob(d+'/dep-*.log'); ids={}
    for l in logs:
        t,i=tag_of(l)
        if t: ids[i]=t
    bad=0
    for l in logs:
        t,i=tag_of(l)
        if not t: continue
        refs=set(re.findall(r'/opt/[^/\s:]+-([0-9a-f]{8})/',open(l,errors='ignore').read()))
        for r in refs-{i}:
            u=ids.get(r)
            if u and end[u]>start[t]+0.05:
                bad+=1; print(f"  BAD {S}: {t} 开始 {start[t]:.1f} 早于 {u} 结束 {end[u]:.1f}")
    print(f"{S}: {len(ids)} 节点, 违规 {bad}")
