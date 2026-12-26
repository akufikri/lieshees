const $=id=>document.getElementById(id), repo='https://github.com/akufikri/lieshees#'
const slides=[
['A familiar host','A visitor opens your site. Guard matches the domain to its configured destination and forwards the request to the origin.','architecture'],
['A visitor challenge','When a rule calls for verification, a visitor can complete a short challenge. The application still checks their access rights.','visitor-challenge-flow'],
['A local record','With telemetry enabled, Guard queues a short record for the local backend. A full queue can lose events while requests continue.','request-telemetry']]
let page=0
function show(n){
 page=(n+3)%3
 $('count').textContent='Example 0'+(page+1)+' / 03'
 $('scene').textContent=slides[page][0]
 $('detail').textContent=slides[page][1]
 $('read').href=repo+slides[page][2]
 paint($('land'),page+2)
}
$('prev').onclick=()=>show(page-1)
$('next').onclick=()=>show(page+1)
function menu(open){$('links').classList.toggle('open',open);$('menu').setAttribute('aria-expanded',open);$('menu').textContent=open?'Close':'Menu'}
$('menu').onclick=()=>menu(!$('links').classList.contains('open'))
$('links').onclick=()=>menu(false)
document.addEventListener('keydown',e=>{if(e.key==='Escape')menu(false)})
document.querySelectorAll('#docs a').forEach(a=>a.href=repo+a.hash.slice(1))
function paint(cv,k){
 const w=cv.width=Math.min(1900,Math.round(cv.clientWidth*1.6)),h=cv.height=Math.round(w*cv.clientHeight/cv.clientWidth),c=cv.getContext('2d')
 let seed=654+k
 const rand=()=> (seed=seed*16807%2147483647)/2147483647
 const {sin,cos,exp,hypot,abs}=Math
 const u=Math.min(w,h),cx=w*(k===0&&w>h?.64:.52),cy=h*(k===0?.353:.4),r=u*(k===0?.213:.18)
 const fill=(color)=>{c.fillStyle=color;c.fillRect(0,0,w,h)}
 const dot=(x,y,s,a)=>{c.fillStyle='rgba(255,244,219,'+a+')';c.fillRect(x,y,s,s)}
 fill('#201f1e')
 const light=c.createRadialGradient(cx,cy,0,cx,cy,u*.91)
 ;['#fff9de','#e4d9c1','#877e70','#433f39','#252422','#161616'].forEach((v,i)=>light.addColorStop([0,.22,.33,.5,.74,1][i],v));fill(light)
 for(let j=0;j<1800;j++)dot(rand()*w,rand()*h,rand()**6*u*.005+.65,rand()*.7)
 c.save();c.translate(cx,cy);c.rotate([-.39,.55,-.8,.02,1.2,-.3,.7,.12,1.55][k]);if(k===1||k===6)c.scale(.58,.58);if(k===5)c.scale(2.6,2.6)
 for(let j=0;j<21000;j++){
 let t=rand()*6.283,d=r*(1.04+rand()**3*.82)
 dot(cos(t)*d,sin(t)*d,rand()*2+.2,rand()*.4)
 }
 for(let j=0;j<8;j++){
 c.beginPath();c.ellipse(0,0,r*(1.62+j*.19),r*(.22+j*.028),0,0,7);c.strokeStyle='#fff7da65';c.lineWidth=.65;c.stroke()
 }
 const moon=c.createRadialGradient(r*.4,-r*.55,0,0,0,r)
 moon.addColorStop(0,'#090909');moon.addColorStop(.8,'#201e1b');moon.addColorStop(.98,'#514b40');moon.addColorStop(1,'#fff7dc')
 c.fillStyle=moon;c.beginPath();c.arc(0,0,r,0,7);c.fill()
 for(let j=0;j<52000;j++){
 let x=(rand()-.5)*w*1.4,y=r*(.22-.07*(x/r)**2)+r*(rand()+rand()+rand()-1.5)*(.025+.12*abs(x/r))
 dot(x,y,rand()*2.1,.15+rand()*.67)
 }
 c.restore()
 if(k===7){for(let i=0;i<30;i++){c.beginPath();c.ellipse(cx,cy,r*1.9,r*.4,i*.103,0,7);c.strokeStyle='#ede0be88';c.stroke()}}
 if(k===2||k===3||k===5||k===8){
 for(let i=0;i<240;i++){
 c.beginPath()
 for(let j=0;j<200;j++){
 let a=j*.023+i*.012,d=u*(.15+j*.003+i*.00045+.04*sin(i*.06+j*.09))
 c.lineTo(cx+d*cos(a),cy+d*sin(a))
 }
 c.strokeStyle='#fff9de3a';c.lineWidth=.9;c.stroke()
 }
}
 for(let j=0;j<10;j++){
 c.beginPath();c.moveTo(0,h)
 for(let x=0;x<=w;x++){
 let t=x/w,b=.72+j*.036-(k===0?.33:.46)*abs(t-.55),v=0
 for(let i=0;i<9;i++)v+=sin(t*12*2**i+j*87+k)/1.74**i
 c.lineTo(x,h*(b+v*.042+rand()*.006))
 }
 c.lineTo(w,h);c.closePath();c.fillStyle='rgb('+(81-j*7)+','+(77-j*6.6)+','+(68-j*5.6)+')';c.fill()
 }
 let im=c.getImageData(0,0,w,h),p=im.data
 for(let i=0;i<p.length;i+=4){let y=i/p.length,x=(i/4%w)/w,g=(rand()-.5)*32,s=k===0?Math.min(1,.42+y*5,1.65-y*1.35):1
 for(let j=0;j<3;j++)p[i+j]=p[i+j]*s+g*.76}
 c.putImageData(im,0,0)
 if(k===5||k===8){c.globalCompositeOperation='difference';fill('#eae3d1')}
}
function wave(){
 let cv=$('wave'),w=cv.width=cv.clientWidth*1.5,h=cv.height=cv.clientHeight*1.5,c=cv.getContext('2d')
 for(let i=0;i<38000;i++){
 let x=Math.random(),t=i%4,z=Math.random()+Math.random()+Math.random()-1.5
 let y=.52+.115*Math.sin(11*x+t*.84)+.08*Math.sin(x*16+t)+z*(i<850?.56:.038+.05*Math.sin(x*6)**2)
 let a=i<850?Math.random()**6*5+.6:Math.random()*1.6+.2
 c.fillStyle='rgba(244,234,207,'+Math.random()*.75+')';c.fillRect(x*w,y*h,a,a)
 }
}
function render(){paint($('sky'),0);wave();paint($('portrait'),1);show(page);document.querySelectorAll('#docs canvas').forEach((cv,i)=>paint(cv,5+i))}
let timer,width=innerWidth
window.onresize=()=>{if(width!==innerWidth){width=innerWidth;clearTimeout(timer);timer=setTimeout(render,170)}}
render()
fetch('https://api.github.com/repos/akufikri/lieshees',{headers:{Accept:'application/vnd.github+json'}})
 .then(r=>r.ok?r.json():Promise.reject())
 .then(d=>{$('star-count').textContent=Number(d.stargazers_count).toLocaleString('en-US')})
 .catch(()=>{})
