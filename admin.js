async function render(){
 const cfg=await api('config')
 const hosts=card(body,'network','Sunshine 主机')
 const list=node(hosts,'div','limited')
 const input=field(hosts,'主机名或 IPv4','')
 input.placeholder='192.168.1.20'
 const add=node(hosts,'button',null,'添加主机')
 const result=node(hosts,'p')
 let busy=false
 async function pair(host){
  if(busy)return
  busy=true
  try{
   const {pin}=await api('config',{action:'pair',host})
   result.textContent='请在 Sunshine 输入 '+pin+' · 90 秒内有效'
   for(let i=0;i<48;i++){
    await new Promise(r=>setTimeout(r,2000))
    const {status}=await api('config',{action:'status'})
    if(status!=='pending'){result.textContent=status==='paired'?'配对成功':'配对失败，请检查主机';return}
   }
   result.textContent='配对超时'
  }catch{result.textContent='无法配对，请检查运行组件和主机地址'}
  finally{busy=false}
 }
 function rows(){
  list.replaceChildren()
  for(const h of cfg.hosts){
   const r=node(list,'div','line')
   node(r,'span',null,h)
   node(r,'button',null,'配对').onclick=()=>pair(h)
   node(r,'button',null,'移除').onclick=async()=>{
    if(await ask('从主机列表移除 '+h+'？主机端的授权不会被撤销。')){
     try{Object.assign(cfg,await api('config',{action:'remove',host:h}));rows()}catch{offline()}
    }
   }
  }
  if(!cfg.hosts.length)node(list,'p','empty','尚未添加主机。也可以在电视端发现局域网主机。')
 }
 rows()
 add.onclick=async()=>{
  try{Object.assign(cfg,await api('config',{action:'add',host:input.value.trim()}));input.value='';rows()}
  catch{warn('无法添加，请检查主机地址')}
 }
 const options=node(card(body,'screen','画质与延迟'),'div','options')
 const resolution=field(options,'分辨率',cfg.resolution,['720','1080','1440','4K'].map(v=>[v,v==='4K'?v:v+'p']))
 const fps=field(options,'帧率',cfg.fps,[30,60,90,120].map(v=>[v,v+' fps']))
 const bitrate=field(options,'码率 · Mbps',cfg.bitrate)
 bitrate.type='number';bitrate.min=1;bitrate.max=150
 const latency=field(options,'显示策略',cfg.latency,[['fast','低延迟'],['smooth','平滑优先']])
 const pad=field(card(body,'apps','手柄'),'多手柄支持',String(cfg.multi),[['true','启用'],['false','关闭']])
 node(body,'button','primary','保存串流设置').onclick=async()=>{
  try{await api('config',{action:'save',resolution:resolution.value,fps:+fps.value,bitrate:+bitrate.value,latency:latency.value,multi:pad.value==='true'});warn('已保存，下次启动串流时生效')}
  catch{warn('保存失败，请检查码率和应用状态')}
 }
}
render().catch(offline)
