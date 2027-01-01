const canvas=document.querySelector('canvas'), ctx=canvas.getContext('2d');
ctx.scale(2,2);
const steps=[...document.querySelectorAll('.step')], play=document.querySelector('#play');
const reduce=matchMedia('(prefers-reduced-motion: reduce)');
let time=0, frame, last;
function project([x,y,z]){
 return [380+(x-y)*1.06,290+(x+y)*.49-z*1.22];
}
function path(points,color,fill,width=2){
 ctx.beginPath();
 for(const point of points) ctx.lineTo(...project(point));
 if(fill){ctx.closePath();ctx.fillStyle=fill;ctx.fill()}
 ctx.lineWidth=width;ctx.strokeStyle=color;ctx.stroke();
}
function rect(x,y,z,w,d){
 return [[x,y,z],[x+w,y,z],[x+w,y+d,z],[x,y+d,z]];
}
function box(x,y,z,w,d,h,colors){
 const bottom=rect(x,y,z,w,d),top=rect(x,y,z+h,w,d);
 for(const i of [1,2]) path([bottom[i],bottom[i+1],top[i+1],top[i]],'#252e29',colors[i]);
 path(top,'#252e29',colors[0]);
}
const clamp=n=>Math.max(0,Math.min(1,n));
function ease(n){let v=clamp(n);return v*v*(3-2*v)}
function draw(t){
 ctx.clearRect(0,0,760,480);
 for(let i=-500;i<=500;i+=25){
 path([[i,-600,0],[i,600,0]],'#dcded6',null,1);
 path([[-600,i,0],[600,i,0]],'#dcded6',null,1);
 }
 const stage=Math.min(2,Math.floor(t/3));
 steps.forEach((b,i)=>b.setAttribute('aria-pressed',String(i===stage)));
 const outline=rect(-130,-80,0,260,160);
 if(t<2.4){
 const n=t/0.6,i=Math.floor(n),a=outline[i],b=outline[(i+1)%4];
 const tip=a.map((v,j)=>v+(b[j]-v)*(n-i));
 path([...outline.slice(0,i+1),tip],'#252e29',null,4);
 ctx.beginPath();ctx.arc(...project(tip),8,0,2*Math.PI);ctx.fillStyle='#e95311';ctx.fill();return;
 }
 const lift=95*ease((t-6)/1.1);
 for(let i=0;i<4;i++){
 const h=95*ease((t-7-i*.32)/.65);
 if(h)box(i%2?96:-114,i<2?-64:46,lift-h,18,18,h,['#548374','#25493f','#386555']);
 }
 const thickness=16*ease((t-3)/1.8);
 box(-130,-80,lift,260,160,thickness,['#ffae68','#c26330','#ed8442']);
 if(stage===1)path([[0,0,thickness],[0,0,thickness+40]],'#a03509',null,3);
}
function stop(){cancelAnimationFrame(frame);frame=null;play.textContent=time>=9?'Replay':'Play'}
function tick(now){
 time=Math.min(9,time+(now-last)/1000);last=now;draw(time);
 if(time>=9)stop();else frame=requestAnimationFrame(tick);
}
function start(){
 if(time>=9)time=0;
 last=performance.now();play.textContent='Pause';frame=requestAnimationFrame(tick);
}
play.onclick=()=>frame?stop():start();
steps.forEach((b,i)=>b.onclick=()=>{
 stop();time=i*3+(reduce.matches?2.99:0);draw(time);
 if(!reduce.matches)start();
});
draw(9);time=9;stop();
const observer=new IntersectionObserver(([entry])=>{
 if(entry.isIntersecting){
 if(!reduce.matches && time===9)start();
 observer.disconnect();
 }
},{threshold:.5});
observer.observe(canvas);
reduce.addEventListener('change',stop);
