"use strict";var AgentationToolbar=(()=>{var R=Object.defineProperty;var X=Object.getOwnPropertyDescriptor;var z=Object.getOwnPropertyNames;var W=Object.prototype.hasOwnProperty;var U=(n,e)=>{for(var t in e)R(n,t,{get:e[t],enumerable:!0})},V=(n,e,t,i)=>{if(e&&typeof e=="object"||typeof e=="function")for(let o of z(e))!W.call(n,o)&&o!==t&&R(n,o,{get:()=>e[o],enumerable:!(i=X(e,o))||i.enumerable});return n};var Y=n=>V(R({},"__esModule",{value:!0}),n);var J={};U(J,{GUIDE_POPOVER_REOPEN_DELAY_MS:()=>$,GUIDE_SYNC_RETRY_MS:()=>D,TroupeAnnotationOverlay:()=>A,buildElementPath:()=>E,buildShortLabel:()=>P,mountOverlay:()=>S});function B(n,e){let t=document.createElement("div");t.className="popover";let i=Math.min(332,Math.max(240,window.innerWidth-24)),o=Math.max(12,Math.min(window.innerWidth-i-12,n.x+14)),s=Math.max(12,Math.min(window.innerHeight-190,n.y+14));t.style.left=`${o}px`,t.style.top=`${s}px`;let r=document.createElement("div");r.className="pop-head";let a=document.createElement("span");a.className="pop-title",a.textContent=n.title;let c=document.createElement("span");c.className="pop-pill",c.textContent="Auto-crop on add",r.append(a,c);let d=document.createElement("textarea");d.className="pop-input",n.guide?.draftComment&&(d.value=n.guide.draftComment),d.placeholder=n.kind==="guide"?`Describe alignment change at ${n.title}\u2026`:"What should change on this element\u2026";let l=document.createElement("div");if(l.className="pop-foot",n.guide){let p=n.guide,x=document.createElement("div");x.className="pop-links";let y=document.createElement("button");if(y.type="button",y.className="pop-link",y.textContent="Remove guide",y.addEventListener("click",()=>e.onRemoveGuide(p.id)),x.appendChild(y),typeof n.guideGapPx=="number"&&n.guideGapPx>0){let b=n.guideGapPx,w=document.createElement("button");w.type="button",w.className="pop-link measure",w.textContent=`Save spacing (${b}px)`,w.addEventListener("click",()=>{e.onSwitchToSpacing({title:`Spacing \xB7 ${b}px (${p.axis})`,x:n.x,y:n.y,kind:"measurement",measurement:{axis:p.axis,positionPx:p.pos,gapPx:b}})}),x.appendChild(w)}l.appendChild(x)}else{let p=document.createElement("span");p.className="pop-hint";let x=/mac/i.test(navigator.platform||navigator.userAgent);p.textContent=x?"\u2318Enter to add":"Ctrl+Enter to add",l.appendChild(p)}let u=document.createElement("div");u.className="pop-error",u.style.display="none";let f=document.createElement("div");f.className="pop-actions";let m=document.createElement("button");m.type="button",m.className="btn btn-sec",m.textContent="Cancel",m.addEventListener("click",()=>e.onCancel());let g=document.createElement("button");g.type="button",g.className="btn btn-pri",g.textContent="Add comment";let h=!1,v=async()=>{if(h)return;let p=d.value.trim();if(!p)return;h=!0,g.disabled=!0,g.textContent="Saving\u2026",u.style.display="none";let x=Math.round(n.x),y=Math.round(n.y),b={x,y,comment:p,element:n.summary?.element??n.title,elementPath:n.summary?.elementPath??n.guide?.targetSelector??n.title,fullPath:n.summary?.fullPath,cssClasses:n.summary?.cssClasses,nearbyText:n.summary?.nearbyText,computedStyles:n.summary?.computedStyles,reactComponents:n.summary?.reactComponents,boundingBox:n.rect??n.summary?.boundingBox,viewportWidth:n.viewportWidth??window.innerWidth,kind:n.kind};n.guide?b.measurement={axis:n.guide.axis,positionPx:n.guide.pos,toSelector:n.guide.targetSelector,deltaPx:n.guide.deltaPx}:n.measurement&&(b.measurement={axis:n.measurement.axis,positionPx:n.measurement.positionPx,toSelector:n.summary?.elementPath,gapPx:n.measurement.gapPx});let w=e.onHideSelectionForCapture();t.style.display="none";let N=await e.onSubmit(b,{comment:p,pinX:x,pinY:y});if(h=!1,!N.ok){if(!t.isConnected)return;t.style.display="flex",e.onRestoreSelectionAfterError(t,w),g.disabled=!1,g.textContent="Retry",u.textContent="Could not save annotation. Try again.",u.style.display="block";return}e.onSaved(t,N.id,p,x,y)};return g.addEventListener("click",()=>{v()}),d.addEventListener("keydown",p=>{(p.metaKey||p.ctrlKey)&&p.key==="Enter"&&(p.preventDefault(),v())}),f.append(m,g),l.appendChild(f),t.append(r,d,u,l),{pop:t,textarea:d}}var K=["display","position","width","height","padding","margin","gap","font-size","line-height","font-weight","border-radius"];function P(n){let e=n.tagName.toLowerCase();if(n.id)return`${e}#${n.id}`;let t=typeof n.className=="string"?n.className.trim().split(/\s+/).filter(Boolean):[];return t.length>0?`${e}.${t.slice(0,2).join(".")}`:e}function E(n,e=4){let t=[],i=n;for(;i&&i!==document.body&&t.length<e&&(t.unshift(P(i)),!i.id);)i=i.parentElement;return t.join(" > ")||n.tagName.toLowerCase()}function j(n){let e=Object.keys(n).find(s=>s.startsWith("__reactFiber$")||s.startsWith("__reactInternalInstance$"));if(!e)return;let t=[],i=n[e],o=0;for(;i&&t.length<5&&o<40;){o+=1;let s=i.type,r=typeof s=="function"||typeof s=="object"&&s!==null?s.displayName||s.name:void 0;r&&/^[A-Z]/.test(r)&&!t.includes(r)&&t.push(r),i=i.return}return t.length>0?t.join(" < "):void 0}function q(n){let e=window.getComputedStyle(n),t=[];for(let i of K){let o=e.getPropertyValue(i);o&&o!=="normal"&&o!=="none"&&o!=="0px"&&o!=="static"&&t.push(`${i}: ${o}`)}return t.join("; ")}function M(n){let e=n.getBoundingClientRect(),t=(n.textContent??"").trim().replace(/\s+/g," ").slice(0,120),i=typeof n.className=="string"&&n.className.trim()?n.className.trim().slice(0,200):void 0;return{element:P(n),elementPath:E(n,4),fullPath:E(n,10),cssClasses:i,nearbyText:t||void 0,computedStyles:q(n)||void 0,reactComponents:j(n),boundingBox:{x:Math.round(e.x),y:Math.round(e.y),width:Math.round(e.width),height:Math.round(e.height)}}}function C(n,e,t){let i=document.querySelectorAll("main *, header *, section *, form *, article *"),o=null,s=25;for(let r of Array.from(i).slice(0,250)){if(r.id===t||r.closest(`#${t}`))continue;let a=r.getBoundingClientRect();if(a.width<16||a.height<12)continue;let c=n==="vertical"?a.left:a.top,d=Math.round(c-e),l=Math.abs(d);l>=1&&l<s&&(s=l,o={selector:P(r),elementPath:E(r,4),deltaPx:d,rect:{x:Math.round(a.x),y:Math.round(a.y),width:Math.round(a.width),height:Math.round(a.height)}})}return o}var I=`
:host {
  all: initial;
  position: fixed !important;
  inset: 0 !important;
  z-index: 2147483647 !important;
  pointer-events: none !important;
  font-family: Inter, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif !important;
  --ov-bg: #1b1c1f;
  --ov-fg: #ededef;
  --ov-muted: #9ca3af;
  --ov-input-bg: #141518;
  --ov-border: #34363b;
  --ov-btn-sec: #2a2c31;
  --ov-btn-sec-border: #3f424a;
  --ov-shadow: 0 1px 2px rgba(0,0,0,0.5), 0 6px 8px -4px rgba(0,0,0,0.5);
}
@media (prefers-color-scheme: light) {
  :host {
    --ov-bg: #ffffff;
    --ov-fg: #18181b;
    --ov-muted: #52525b;
    --ov-input-bg: #f4f4f5;
    --ov-border: #d4d4d8;
    --ov-btn-sec: #f4f4f5;
    --ov-btn-sec-border: #d4d4d8;
    --ov-shadow: 0 1px 2px rgba(0,0,0,0.08), 0 6px 12px -4px rgba(0,0,0,0.12);
  }
}
* { box-sizing: border-box; }
.layer { position: fixed; inset: 0; pointer-events: none; }
.layer.capture { pointer-events: auto; cursor: crosshair; }
.layer.comment-mode { pointer-events: auto; cursor: default; }
.layer.ruler-v { pointer-events: auto; cursor: ew-resize; }
.layer.ruler-h { pointer-events: auto; cursor: ns-resize; }
.hover-box {
  position: fixed;
  border: 1.5px solid #3b82f6;
  background: rgba(59, 130, 246, 0.08);
  border-radius: 4px;
  pointer-events: none;
  display: none;
}
.selected-box {
  position: fixed;
  border: 2px solid #3b82f6;
  background: rgba(59, 130, 246, 0.12);
  box-shadow: 0 0 0 1px rgba(59, 130, 246, 0.28);
  border-radius: 4px;
  pointer-events: none;
  display: none;
}
.selected-box.rect {
  border-style: dashed;
  background: rgba(59, 130, 246, 0.10);
  border-radius: 6px;
}
.drag-box {
  position: fixed;
  border: 1.5px dashed #3b82f6;
  background: rgba(59, 130, 246, 0.10);
  border-radius: 6px;
  pointer-events: none;
  display: none;
}
.pin {
  position: fixed;
  width: 22px;
  height: 22px;
  margin-left: -11px;
  margin-top: -11px;
  border-radius: 9999px;
  background: #3b82f6;
  color: #ffffff;
  font-size: 12px;
  font-weight: 500;
  display: flex;
  align-items: center;
  justify-content: center;
  box-shadow: 0 0 0 2px #ffffff, 0 2px 4px rgba(0,0,0,0.35);
  pointer-events: auto;
  cursor: pointer;
}
.pin.guide-pin { background: #ef4444; }
.saved-rect {
  position: fixed;
  border: 1.5px dashed #3b82f6;
  background: rgba(59, 130, 246, 0.06);
  border-radius: 6px;
  pointer-events: none;
}
.guide-preview {
  position: fixed;
  pointer-events: none;
  display: none;
}
.guide-preview.vertical {
  top: 0;
  bottom: 0;
  width: 0;
  border-left: 1.5px dashed rgba(239, 68, 68, 0.85);
}
.guide-preview.horizontal {
  left: 0;
  right: 0;
  height: 0;
  border-top: 1.5px dashed rgba(239, 68, 68, 0.85);
}
.guide-preview-badge {
  position: fixed;
  height: 22px;
  padding: 0 8px;
  border-radius: 4px;
  background: rgba(24, 24, 27, 0.92);
  color: #ffffff;
  box-shadow: 0 0 0 1px rgba(239, 68, 68, 0.65), 0 2px 6px rgba(0,0,0,0.3);
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 11px;
  line-height: 22px;
  pointer-events: none;
  display: none;
  white-space: nowrap;
}
.guide-hit {
  position: fixed;
  pointer-events: auto;
  touch-action: none;
  display: flex;
  align-items: center;
  justify-content: center;
}
.guide-hit.vertical {
  top: 0;
  bottom: 0;
  width: 16px;
  margin-left: -8px;
  cursor: ew-resize;
}
.guide-hit.horizontal {
  left: 0;
  right: 0;
  height: 16px;
  margin-top: -8px;
  cursor: ns-resize;
}
.guide-line {
  background: #ef4444;
  pointer-events: none;
  transition: background-color 120ms ease, box-shadow 120ms ease, width 120ms ease, height 120ms ease;
}
.guide-hit.vertical .guide-line {
  width: 1.5px;
  height: 100%;
}
.guide-hit.horizontal .guide-line {
  height: 1.5px;
  width: 100%;
}
.guide-hit:hover .guide-line,
.guide-hit.dragging .guide-line {
  background: #dc2626;
  box-shadow: 0 0 0 2px rgba(239, 68, 68, 0.25);
}
.guide-hit.vertical:hover .guide-line,
.guide-hit.vertical.dragging .guide-line {
  width: 2.5px;
}
.guide-hit.horizontal:hover .guide-line,
.guide-hit.horizontal.dragging .guide-line {
  height: 2.5px;
}
.guide-handle {
  position: absolute;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: 9999px;
  background: #ef4444;
  color: #ffffff;
  box-shadow: 0 0 0 1.5px rgba(255,255,255,0.9), 0 1px 4px rgba(0,0,0,0.35);
  pointer-events: none;
  transition: transform 120ms ease, background-color 120ms ease;
}
.guide-hit.vertical .guide-handle {
  top: 12px;
  width: 14px;
  height: 28px;
  flex-direction: column;
  gap: 2px;
}
.guide-hit.horizontal .guide-handle {
  left: 12px;
  width: 28px;
  height: 14px;
  flex-direction: row;
  gap: 2px;
}
.guide-hit:hover .guide-handle,
.guide-hit.dragging .guide-handle {
  background: #dc2626;
  transform: scale(1.08);
}
.guide-handle-dot {
  width: 3px;
  height: 3px;
  border-radius: 9999px;
  background: rgba(255, 255, 255, 0.92);
}
.guide-badge {
  position: fixed;
  height: 20px;
  padding: 0 7px;
  border-radius: 4px;
  background: #ef4444;
  color: #ffffff;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 11px;
  line-height: 20px;
  box-shadow: 0 1px 3px rgba(0,0,0,0.3);
  pointer-events: auto;
  touch-action: none;
  user-select: none;
  white-space: nowrap;
}
.guide-badge.vertical { cursor: ew-resize; }
.guide-badge.horizontal { cursor: ns-resize; }
.guide-badge:hover,
.guide-badge.dragging {
  background: #dc2626;
  box-shadow: 0 0 0 1.5px rgba(255,255,255,0.85), 0 2px 6px rgba(0,0,0,0.35);
}
.guides-layer.passthrough .guide-hit,
.guides-layer.passthrough .guide-badge,
.pins-layer.passthrough .pin {
  pointer-events: none;
}
.popover {
  position: fixed;
  width: min(332px, calc(100vw - 24px));
  padding: 14px;
  border-radius: 8px;
  background: var(--ov-bg);
  color: var(--ov-fg);
  box-shadow: 0 0 0 0.5px var(--ov-border), var(--ov-shadow);
  display: flex;
  flex-direction: column;
  gap: 10px;
  pointer-events: auto;
}
.pop-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
.pop-title {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 12px;
  color: var(--ov-fg);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.pop-pill {
  font-size: 12px;
  line-height: 16px;
  padding: 2px 7px;
  border-radius: 9999px;
  background: rgba(34, 197, 94, 0.14);
  color: #22c55e;
  box-shadow: 0 0 0 0.5px rgba(34, 197, 94, 0.34);
  flex-shrink: 0;
}
.pop-input {
  width: 100%;
  min-height: 62px;
  padding: 8px 10px;
  border-radius: 6px;
  border: 0;
  background: var(--ov-input-bg);
  color: var(--ov-fg);
  font-size: 13px;
  line-height: 20px;
  font-family: inherit;
  resize: none;
  outline: none;
  box-shadow: 0 0 0 2px #6b7280;
}
.pop-foot { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px; }
.pop-links { display: flex; align-items: center; gap: 10px; }
.pop-error { font-size: 12px; color: #f87171; }
.pop-hint { font-size: 12px; color: var(--ov-muted); font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
.pop-link {
  background: none; border: 0; padding: 0; color: #f87171;
  font-size: 12px; text-decoration: underline; cursor: pointer;
}
.pop-link.measure { color: #ec4899; }
.pop-actions { display: flex; gap: 8px; }
.btn {
  height: 28px; padding: 0 11px; border-radius: 6px; border: 0;
  font-size: 12px; font-weight: 500; cursor: pointer;
}
.btn-sec { background: var(--ov-btn-sec); color: var(--ov-fg); box-shadow: 0 0 0 0.5px var(--ov-btn-sec-border); }
.btn-pri { background: #0e72cc; color: #ffffff; box-shadow: 0 0 0 0.5px #0e72cc; }
`;var T=class{sessionId=null;sessionPromise=null;bridgeSessionInit=null;bridgeNonce=null;disposed=!1;reqSeq=0;pendingOutbox=new Map;outbox=[];constructor(e){this.setBridgeNonce(e)}drainOutbox(){let e=this.outbox;return this.outbox=[],e}setBridgeNonce(e){typeof e=="string"&&e.length>0&&(this.bridgeNonce=e)}getEndpoint(){return window.__TERMUL_AGENTATION_ENDPOINT__}getTabId(){return window.__TERMUL_TAB_ID__}preferHostBridge(){return!!this.bridgeNonce&&window.location.protocol==="https:"}handleOutboxAck(e){if(e.sessionId&&(this.sessionId=e.sessionId),!e.reqId)return;let t=this.pendingOutbox.get(e.reqId);t&&(this.pendingOutbox.delete(e.reqId),window.clearTimeout(t.timer),t.resolve({ok:!!e.ok,id:e.id,sessionId:e.sessionId,error:e.error}))}removeFromOutbox(e){let t=this.outbox.length;return this.outbox=this.outbox.filter(i=>i.reqId!==e),this.outbox.length!==t}destroy(){this.disposed=!0;for(let[e,t]of this.pendingOutbox){window.clearTimeout(t.timer);let i=this.removeFromOutbox(e);t.resolve({ok:!1,error:"Overlay unmounted",drained:!i})}this.pendingOutbox.clear()}async withSessionInitGate(e,t){if(this.disposed)return e;for(;!this.sessionId&&this.bridgeSessionInit;)if(await this.bridgeSessionInit,this.disposed)return e;if(this.disposed)return e;let i=null;this.sessionId||(this.bridgeSessionInit=new Promise(s=>{i=s}));let o=()=>{if(i){let s=i;i=null,this.bridgeSessionInit=null,s()}};try{return await t(o)}finally{o()}}async sendViaHostBridge(e,t){if(!this.bridgeNonce)return{ok:!1,error:"Host bridge unavailable",drained:!1};let i=`ov-${Date.now()}-${++this.reqSeq}`,o={reqId:i,nonce:this.bridgeNonce,kind:e,url:window.location.href,sessionId:this.sessionId??void 0,payload:t};return this.outbox.push(o),await new Promise(s=>{let r=window.setTimeout(()=>{this.pendingOutbox.delete(i);let a=this.removeFromOutbox(i);s({ok:!1,error:"Host bridge timed out",drained:!a})},6e3);this.pendingOutbox.set(i,{resolve:a=>s({drained:!1,...a}),timer:r})})}async ensureHttpSession(){if(this.sessionId)return this.sessionId;let e=window.__TERMUL_AGENTATION_SESSION_ID__;if(e)return this.sessionId=e,e;let t=this.getEndpoint();return t?(this.sessionPromise||(this.sessionPromise=(async()=>{try{let i=await fetch(`${t}/sessions`,{method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify({url:window.location.href})});if(!i.ok)return null;let o=await i.json();if(o.id)return this.sessionId=o.id,o.id}catch{}return null})().finally(()=>{this.sessionId||(this.sessionPromise=null)})),this.sessionPromise):null}async postAnnotation(e){return this.withSessionInitGate({ok:!1},async t=>{let i={url:window.location.href,timestamp:Date.now(),tabId:this.getTabId(),viewportWidth:window.innerWidth,...e};if(this.preferHostBridge()){let s=await this.sendViaHostBridge("annotation",i);if(s.ok)return{ok:!0,id:s.id};if(s.drained||this.disposed)return{ok:!1}}let o=this.getEndpoint();if(o){let s=await this.ensureHttpSession();if(t(),this.disposed)return{ok:!1};if(s)try{let r=await fetch(`${o}/sessions/${s}/annotations`,{method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify(i)});if(r.ok)return{ok:!0,id:(await r.json().catch(()=>null))?.id}}catch{}}if(!this.preferHostBridge()&&this.bridgeNonce&&!this.disposed){let s=await this.sendViaHostBridge("annotation",i);if(s.ok)return{ok:!0,id:s.id}}return!o&&!this.bridgeNonce?{ok:!0}:{ok:!1}})}async postAction(e){return this.withSessionInitGate(!1,async t=>{let i=JSON.stringify({viewportWidth:window.innerWidth,...e,tabId:this.getTabId()});if(this.preferHostBridge()){let s=await this.sendViaHostBridge("action",{output:i});if(s.ok)return!0;if(s.drained||this.disposed)return!1}let o=this.getEndpoint();if(o){let s=await this.ensureHttpSession();if(t(),this.disposed)return!1;if(s)try{if((await fetch(`${o}/sessions/${s}/action`,{method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify({sessionId:s,tabId:this.getTabId(),annotations:[],output:i,timestamp:new Date().toISOString()})})).ok)return!0}catch{}}return!this.preferHostBridge()&&this.bridgeNonce&&!this.disposed?(await this.sendViaHostBridge("action",{output:i})).ok:!1})}};function _(n){let e=n.axis==="vertical"?`x ${n.pos}px`:`y ${n.pos}px`;return typeof n.deltaPx=="number"&&n.deltaPx!==0?`${e} \xB7 ${n.deltaPx>0?`+${n.deltaPx}`:n.deltaPx}px off`:e}function L(n){return Math.max(68,Math.ceil(n.length*7.2+18))}function O(n,e,t){let i=new Map,o=Math.max(160,e),s=Math.max(120,t),r=n.filter(l=>l.axis==="vertical").sort((l,u)=>l.pos-u.pos),a=[];for(let l of r){let u=_(l),f=L(u),m=Math.max(8,Math.min(o-f-8,l.pos+8)),g=a.findIndex(h=>h+6<=m);g===-1?(g=a.length,a.push(m+f)):a[g]=m+f,i.set(l.id,{id:l.id,axis:"vertical",text:u,left:m,bottom:14+g*24})}let c=n.filter(l=>l.axis==="horizontal").sort((l,u)=>l.pos-u.pos),d=[];for(let l of c){let u=_(l),f=L(u),m=Math.max(8,Math.min(s-28,l.pos+6)),g=Math.max(8,o-f-8),h=d.findIndex(x=>x.left<=g&&x.bottomEdge+24<=m),v,p;if(h!==-1)v=d[h].left,p=m,d[h].rightEdge=Math.max(d[h].rightEdge,v+f),d[h].bottomEdge=p;else{let x=d.length===0?16:Math.max(16+d.length*116,d[d.length-1].rightEdge+6);if(d.length===0||x<=g)v=Math.min(g,x),p=m,d.push({left:v,rightEdge:v+f,bottomEdge:p});else{h=0;for(let b=1;b<d.length;b+=1)d[b].bottomEdge<d[h].bottomEdge&&(h=b);v=Math.min(g,d[h].left),p=Math.min(s-28,Math.max(m,d[h].bottomEdge+24)),d[h].rightEdge=Math.max(d[h].rightEdge,v+f),d[h].bottomEdge=p}}i.set(l.id,{id:l.id,axis:"horizontal",text:u,left:v,top:p})}return i}function k(n,e,t,i){let o=null;for(let s of n){if(s.axis!==e||s.id===i)continue;let r=Math.abs(Math.round(t-s.pos));(o===null||r<o)&&(o=r)}return o}var G="termul-agentation-host",H="troupe-annotate-pause-animations",$=2e3,D=1500,A=class{host;shadow;layer;hoverBox;selectedBox;dragBox;previewGuideLine;previewGuideBadge;pinsContainer;guidesContainer;popoverEl=null;popoverGuideId=null;popoverTextarea=null;transport;active=!1;hostDrawsDragBox=!1;tool="comment";rulerAxis="vertical";pinsHidden=!1;captureHidden=!1;selectedRect=null;pins=[];guides=[];dragStart=null;lastPointer=null;shiftHeld=!1;draggingGuideId=null;guideReopenTimer=null;guideStream=`gs-${Date.now()}-${Math.random().toString(36).slice(2,8)}`;guideRevision=0;guideSyncRetryTimer=null;destroyed=!1;activeGuideDragCleanup=null;onWindowKeyDown=null;onWindowKeyUp=null;constructor(e){let t=document.getElementById(G);t&&t.remove(),this.host=document.createElement("div"),this.host.id=G,document.body.appendChild(this.host),this.shadow=this.host.attachShadow({mode:"open"}),this.transport=new T(e);let i=document.createElement("style");i.textContent=I,this.shadow.appendChild(i),this.layer=document.createElement("div"),this.layer.className="layer",this.shadow.appendChild(this.layer),this.hoverBox=document.createElement("div"),this.hoverBox.className="hover-box",this.shadow.appendChild(this.hoverBox),this.selectedBox=document.createElement("div"),this.selectedBox.className="selected-box",this.shadow.appendChild(this.selectedBox),this.dragBox=document.createElement("div"),this.dragBox.className="drag-box",this.shadow.appendChild(this.dragBox),this.previewGuideLine=document.createElement("div"),this.previewGuideLine.className="guide-preview vertical",this.shadow.appendChild(this.previewGuideLine),this.previewGuideBadge=document.createElement("div"),this.previewGuideBadge.className="guide-preview-badge",this.shadow.appendChild(this.previewGuideBadge),this.guidesContainer=document.createElement("div"),this.guidesContainer.className="guides-layer",this.shadow.appendChild(this.guidesContainer),this.pinsContainer=document.createElement("div"),this.pinsContainer.className="pins-layer",this.shadow.appendChild(this.pinsContainer),this.host.style.display="none",this.bindEvents()}setBridgeNonce(e){this.transport.setBridgeNonce(e)}drainOutbox(){return this.transport.drainOutbox()}syncHostVisibility(){this.host.style.display=this.active&&!this.captureHidden?"":"none"}hideHoverVisuals(){this.hoverBox.style.display="none"}hideRulerPreview(){this.previewGuideLine.style.display="none",this.previewGuideBadge.style.display="none"}showSelectedBox(e,t){this.selectedRect={rect:e,isRectangle:t},this.selectedBox.className=t?"selected-box rect":"selected-box",this.selectedBox.style.left=`${e.x}px`,this.selectedBox.style.top=`${e.y}px`,this.selectedBox.style.width=`${e.width}px`,this.selectedBox.style.height=`${e.height}px`,this.selectedBox.style.display=this.pinsHidden?"none":"block"}hideSelectedBox(){this.selectedRect=null,this.selectedBox.style.display="none"}clearGuideReopenTimer(){this.guideReopenTimer!==null&&(window.clearTimeout(this.guideReopenTimer),this.guideReopenTimer=null)}effectiveRulerAxis(e=this.shiftHeld){return e?this.rulerAxis==="vertical"?"horizontal":"vertical":this.rulerAxis}updateRulerPreview(e,t,i){if(!this.active||this.tool!=="ruler"||this.popoverEl||this.draggingGuideId||this.pinsHidden){this.hideRulerPreview();return}let o=this.effectiveRulerAxis(i),s=Math.round(o==="vertical"?e:t);this.layer.className=o==="vertical"?"layer ruler-v":"layer ruler-h",this.previewGuideLine.className=`guide-preview ${o}`,this.previewGuideLine.style.display="block",o==="vertical"?(this.previewGuideLine.style.left=`${s}px`,this.previewGuideLine.style.top=""):(this.previewGuideLine.style.top=`${s}px`,this.previewGuideLine.style.left="");let r=k(this.guides,o,s),a=o==="vertical"?`V \xB7 x ${s}px`:`H \xB7 y ${s}px`,c=r!==null?` \xB7 \u0394 ${r}px`:"",l=`${a}${c}${i?o==="vertical"?" \xB7 Release Shift: H":" \xB7 Release Shift: V":o==="vertical"?" \xB7 Shift: H":" \xB7 Shift: V"}`;this.previewGuideBadge.textContent=l,this.previewGuideBadge.style.display="block";let u=Math.max(150,Math.ceil(l.length*6.8+18)),f=Math.max(8,Math.min(window.innerWidth-u-8,e+14)),m=Math.max(8,Math.min(window.innerHeight-30,t+14));this.previewGuideBadge.style.left=`${f}px`,this.previewGuideBadge.style.top=`${m}px`}dispatch(e){switch(e.type){case"outbox_ack":this.transport.handleOutboxAck(e);break;case"set_active":this.active=!!e.active,this.captureHidden=!1,this.clearGuideReopenTimer(),this.active?(this.syncHostVisibility(),this.renderPinsAndGuides()):(this.activeGuideDragCleanup?.(),this.closePopover(),this.hideHoverVisuals(),this.hideRulerPreview(),this.dragStart=null,this.dragBox.style.display="none",this.syncHostVisibility()),this.syncLayerMode();break;case"set_tool":e.tool&&(this.tool=e.tool),(e.axis==="horizontal"||e.axis==="vertical")&&(this.rulerAxis=e.axis),this.clearGuideReopenTimer(),this.closePopover(),this.hideHoverVisuals(),this.hideRulerPreview(),this.dragStart=null,this.dragBox.style.display="none",this.syncLayerMode(),this.active&&this.tool==="ruler"&&this.lastPointer&&!this.pinsHidden&&this.updateRulerPreview(this.lastPointer.x,this.lastPointer.y,this.shiftHeld);break;case"set_pause":this.setAnimationsPaused(!!e.paused);break;case"set_pins_hidden":this.pinsHidden=!!e.hidden,this.pinsHidden?(this.clearGuideReopenTimer(),this.hideHoverVisuals(),this.hideRulerPreview(),this.selectedBox.style.display="none",this.dragBox.style.display="none"):this.popoverEl&&this.selectedRect&&this.showSelectedBox(this.selectedRect.rect,this.selectedRect.isRectangle),this.renderPinsAndGuides();break;case"set_capture_hidden":this.captureHidden=!!e.hidden,this.syncHostVisibility();break;case"set_host_drag_box":this.hostDrawsDragBox=!!e.on,this.hostDrawsDragBox&&(this.dragBox.style.display="none");break;case"place_guide":if(e.axis){let t=e.axis==="vertical"?Math.round(window.innerWidth/3):64;this.addGuide(e.axis,t)}break;case"clear":if(this.clearGuideReopenTimer(),e.ids&&e.ids.length>0){let t=new Set(e.ids),i=this.guides.length,o=this.pins.some(s=>t.has(s.id)&&s.guideId);this.guides=this.guides.filter(s=>!t.has(s.id)),this.pins=this.pins.filter(s=>!t.has(s.id)).map((s,r)=>({...s,num:r+1})),(this.guides.length!==i||o)&&this.syncGuides()}else this.pins=[],this.guides=[],this.closePopover();this.renderPinsAndGuides();break}}setAnimationsPaused(e){let t=document.getElementById(H);if(e&&!t){let i=document.createElement("style");i.id=H,i.textContent="*, *::before, *::after { animation-play-state: paused !important; transition-duration: 0.001ms !important; }",document.head.appendChild(i)}else!e&&t&&t.remove()}syncLayerMode(){this.layer.className="layer";let e=this.active&&(this.tool==="rectangle"||this.tool==="screenshot-area");this.guidesContainer.classList.toggle("passthrough",e),this.pinsContainer.classList.toggle("passthrough",e),this.active&&(this.tool==="rectangle"||this.tool==="screenshot-area"?this.layer.classList.add("capture"):this.tool==="ruler"?this.layer.classList.add(this.effectiveRulerAxis()==="horizontal"?"ruler-h":"ruler-v"):this.layer.classList.add("comment-mode"))}elementUnderPoint(e,t){this.host.style.display="none";let i=document.elementFromPoint(e,t);return this.syncHostVisibility(),!i||i===document.documentElement||i===document.body?null:i}bindEvents(){this.layer.addEventListener("pointermove",e=>{if(this.lastPointer={x:e.clientX,y:e.clientY},this.shiftHeld=e.shiftKey,!this.active||this.popoverEl||this.draggingGuideId)return;if(this.dragStart&&(this.tool==="rectangle"||this.tool==="screenshot-area")){if(this.hostDrawsDragBox||this.pinsHidden&&this.tool==="rectangle"){this.dragBox.style.display="none";return}let o=Math.min(this.dragStart.x,e.clientX),s=Math.min(this.dragStart.y,e.clientY),r=Math.abs(e.clientX-this.dragStart.x),a=Math.abs(e.clientY-this.dragStart.y);this.dragBox.style.display="block",this.dragBox.style.left=`${o}px`,this.dragBox.style.top=`${s}px`,this.dragBox.style.width=`${r}px`,this.dragBox.style.height=`${a}px`;return}if(this.tool==="ruler"){this.hideHoverVisuals(),this.updateRulerPreview(e.clientX,e.clientY,e.shiftKey);return}if(this.hideRulerPreview(),this.tool==="screenshot-area"||this.tool==="rectangle"||this.pinsHidden){this.hideHoverVisuals();return}let t=this.elementUnderPoint(e.clientX,e.clientY);if(!t){this.hideHoverVisuals();return}let i=t.getBoundingClientRect();this.hoverBox.style.display="block",this.hoverBox.style.left=`${i.left}px`,this.hoverBox.style.top=`${i.top}px`,this.hoverBox.style.width=`${i.width}px`,this.hoverBox.style.height=`${i.height}px`}),this.layer.addEventListener("pointerleave",()=>{this.hideHoverVisuals(),this.hideRulerPreview()}),this.layer.addEventListener("pointerdown",e=>{if(!(!this.active||e.button!==0)){if(this.tool==="screenshot-area"){this.dragStart={x:e.clientX,y:e.clientY},this.dragBox.style.display="none";return}if(!this.pinsHidden){if(this.tool==="rectangle"){this.dragStart={x:e.clientX,y:e.clientY},this.dragBox.style.display="none";return}if(this.tool==="ruler"){this.clearGuideReopenTimer();let t=this.effectiveRulerAxis(e.shiftKey),i=Math.round(t==="vertical"?e.clientX:e.clientY),o=this.addGuide(t,i);this.hideRulerPreview(),this.openGuidePopover(o,e.clientX,e.clientY);return}if(this.tool==="comment"){let t=this.elementUnderPoint(e.clientX,e.clientY);if(!t)return;let i=M(t);this.openCommentPopover({title:i.element,x:e.clientX,y:e.clientY,kind:"feedback",summary:i})}}}}),this.layer.addEventListener("pointerup",e=>{if(!this.dragStart)return;let t=Math.min(this.dragStart.x,e.clientX),i=Math.min(this.dragStart.y,e.clientY),o=Math.abs(e.clientX-this.dragStart.x),s=Math.abs(e.clientY-this.dragStart.y);if(this.dragStart=null,this.dragBox.style.display="none",o<8||s<8)return;let r=window.innerWidth,a={x:Math.round(t),y:Math.round(i),width:Math.round(o),height:Math.round(s)};if(this.tool==="screenshot-area"){requestAnimationFrame(()=>{this.transport.postAction({kind:"screenshot_area",rect:a,dpr:window.devicePixelRatio||1,viewportWidth:r})});return}this.openCommentPopover({title:`Rectangle \xB7 ${a.width}\xD7${a.height}px`,x:a.x,y:a.y,kind:"rectangle",rect:a,viewportWidth:r})}),this.onWindowKeyDown=e=>{if(this.active){if(e.key==="Shift"&&!this.shiftHeld&&(this.shiftHeld=!0,this.tool==="ruler"&&this.lastPointer&&!this.popoverEl&&!this.draggingGuideId&&this.updateRulerPreview(this.lastPointer.x,this.lastPointer.y,!0)),e.key==="Escape"){if(this.clearGuideReopenTimer(),this.popoverEl){this.closePopover();return}this.tool==="screenshot-area"&&(this.dragStart=null,this.dragBox.style.display="none",this.transport.postAction({kind:"screenshot_area_cancelled"}));return}this.popoverEl||this.pinsHidden||(this.tool==="ruler"&&(e.key==="h"||e.key==="H")?this.addGuide("horizontal",Math.round(window.innerHeight/4)):this.tool==="ruler"&&(e.key==="v"||e.key==="V")&&this.addGuide("vertical",32))}},this.onWindowKeyUp=e=>{e.key==="Shift"&&this.shiftHeld&&(this.shiftHeld=!1,this.active&&this.tool==="ruler"&&this.lastPointer&&!this.popoverEl&&!this.draggingGuideId&&this.updateRulerPreview(this.lastPointer.x,this.lastPointer.y,!1))},window.addEventListener("keydown",this.onWindowKeyDown),window.addEventListener("keyup",this.onWindowKeyUp)}addGuide(e,t){let i=C(e,t,G),o={id:`guide-${Date.now()}-${Math.random().toString(36).slice(2,6)}`,axis:e,pos:t,deltaPx:i?.deltaPx,targetSelector:i?.selector};return this.guides.push(o),this.renderPinsAndGuides(),this.syncGuides(),o}syncGuides(){if(this.destroyed)return;this.guideSyncRetryTimer!==null&&(window.clearTimeout(this.guideSyncRetryTimer),this.guideSyncRetryTimer=null),this.guideRevision+=1;let e=this.guideRevision,t=this.guides.map(i=>({id:i.id,axis:i.axis,positionPx:i.pos,deltaPx:i.deltaPx,targetSelector:i.targetSelector,commented:this.pins.some(o=>o.guideId===i.id)}));this.transport.postAction({kind:"guides_changed",stream:this.guideStream,revision:e,viewportHeight:window.innerHeight,guides:t}).then(i=>{i||this.destroyed||e!==this.guideRevision||(this.guideSyncRetryTimer=window.setTimeout(()=>{this.guideSyncRetryTimer=null,e===this.guideRevision&&this.syncGuides()},D))})}startGuideDrag(e,t,i,o){if(o.button!==0)return;o.stopPropagation(),o.preventDefault(),this.activeGuideDragCleanup?.(),this.clearGuideReopenTimer();let s=e.axis==="vertical"?o.clientX:o.clientY,r=e.pos,a=!1,c=u=>{let m=(e.axis==="vertical"?u.clientX:u.clientY)-s;if(!a&&Math.abs(m)<2)return;a||(a=!0,this.draggingGuideId=e.id,this.hideRulerPreview(),this.clearGuideReopenTimer(),this.closePopover(!0),t.classList.add("dragging"),i.classList.add("dragging"));let g=e.axis==="vertical"?window.innerWidth:window.innerHeight,h=Math.max(0,Math.min(g,Math.round(r+m)));e.pos=h,e.axis==="vertical"?(t.style.left=`${h}px`,i.style.left=`${Math.max(8,Math.min(window.innerWidth-130,h+8))}px`):(t.style.top=`${h}px`,i.style.top=`${Math.max(8,Math.min(window.innerHeight-28,h+6))}px`),i.textContent=_({axis:e.axis,pos:h})},d=()=>{window.removeEventListener("pointermove",c),window.removeEventListener("pointerup",l),window.removeEventListener("pointercancel",l),t.classList.remove("dragging"),i.classList.remove("dragging"),this.draggingGuideId===e.id&&(this.draggingGuideId=null),this.activeGuideDragCleanup===d&&(this.activeGuideDragCleanup=null)},l=u=>{if(d(),!a){this.openGuidePopover(e,u.clientX,u.clientY);return}let f=C(e.axis,e.pos,G);e.deltaPx=f?.deltaPx,e.targetSelector=f?.selector,this.renderPinsAndGuides(),this.syncGuides(),this.clearGuideReopenTimer();let m=e.axis==="vertical"?e.pos:u.clientX,g=e.axis==="horizontal"?e.pos:u.clientY,h=e.id;this.guideReopenTimer=window.setTimeout(()=>{if(this.guideReopenTimer=null,!this.active||this.pinsHidden||this.draggingGuideId)return;let v=this.guides.find(p=>p.id===h);v&&this.openGuidePopover(v,m,g)},$)};this.activeGuideDragCleanup=d,window.addEventListener("pointermove",c),window.addEventListener("pointerup",l),window.addEventListener("pointercancel",l)}renderPinsAndGuides(){if(this.pinsContainer.innerHTML="",this.guidesContainer.innerHTML="",this.pinsHidden)return;let e=O(this.guides,window.innerWidth,window.innerHeight);for(let t of this.guides){let i=document.createElement("div");i.className=`guide-hit ${t.axis}`,i.dataset.guideId=t.id,t.axis==="vertical"?i.style.left=`${t.pos}px`:i.style.top=`${t.pos}px`;let o=document.createElement("div");o.className="guide-line";let s=document.createElement("div");s.className="guide-handle";for(let c=0;c<3;c+=1){let d=document.createElement("span");d.className="guide-handle-dot",s.appendChild(d)}i.append(o,s);let r=document.createElement("div");r.className=`guide-badge ${t.axis}`,r.dataset.guideId=t.id;let a=e.get(t.id);r.textContent=a?.text??_(t),a&&(r.style.left=`${a.left}px`,a.bottom!==void 0?r.style.bottom=`${a.bottom}px`:a.top!==void 0&&(r.style.top=`${a.top}px`)),i.addEventListener("pointerenter",()=>this.hideRulerPreview()),r.addEventListener("pointerenter",()=>this.hideRulerPreview()),i.addEventListener("pointerdown",c=>this.startGuideDrag(t,i,r,c)),r.addEventListener("pointerdown",c=>this.startGuideDrag(t,i,r,c)),this.guidesContainer.append(i,r)}for(let t of this.pins){if(t.rect){let o=document.createElement("div");o.className="saved-rect",o.style.left=`${t.rect.x}px`,o.style.top=`${t.rect.y}px`,o.style.width=`${t.rect.width}px`,o.style.height=`${t.rect.height}px`,this.pinsContainer.appendChild(o)}let i=document.createElement("div");i.className=t.kind==="guide"?"pin guide-pin":"pin",i.textContent=String(t.num),i.title=`${t.element}: ${t.comment}`,i.style.left=`${t.x}px`,i.style.top=`${t.y}px`,this.pinsContainer.appendChild(i)}}closePopover(e=!1){if(e&&this.popoverGuideId&&this.popoverTextarea){let t=this.guides.find(i=>i.id===this.popoverGuideId);t&&(t.draftComment=this.popoverTextarea.value)}this.popoverEl&&(this.popoverEl.remove(),this.popoverEl=null),this.popoverGuideId=null,this.popoverTextarea=null,this.hideSelectedBox()}openGuidePopover(e,t,i){let o=`${e.axis==="vertical"?"Vertical":"Horizontal"} guide \xB7 ${e.axis==="vertical"?"x":"y"} = ${e.pos}px`,s=k(this.guides,e.axis,e.pos,e.id);this.openCommentPopover({title:o,x:e.axis==="vertical"?e.pos:t,y:e.axis==="horizontal"?e.pos:i,kind:"guide",guide:e,guideGapPx:s??void 0})}openCommentPopover(e){this.closePopover(),this.hideHoverVisuals(),this.hideRulerPreview();let t=e.rect??e.summary?.boundingBox;t&&t.width>0&&t.height>0&&this.showSelectedBox(t,e.kind==="rectangle");let{pop:i,textarea:o}=B(e,{onCancel:()=>{this.clearGuideReopenTimer(),this.closePopover()},onRemoveGuide:s=>{this.clearGuideReopenTimer();let r=this.pins.filter(a=>a.guideId===s).map(a=>a.id);if(r.length>0){let a=new Set(r);this.pins=this.pins.filter(c=>!a.has(c.id)).map((c,d)=>({...c,num:d+1})),this.transport.postAction({kind:"annotations_removed",ids:r})}this.guides=this.guides.filter(a=>a.id!==s),this.closePopover(),this.renderPinsAndGuides(),this.syncGuides()},onSwitchToSpacing:s=>this.openCommentPopover(s),onHideSelectionForCapture:()=>{let s=this.selectedBox.style.display!=="none";return this.selectedBox.style.display="none",s},onRestoreSelectionAfterError:(s,r)=>{r&&s.isConnected&&this.popoverEl===s&&!this.pinsHidden&&(this.selectedBox.style.display="block")},onSubmit:s=>this.transport.postAnnotation(s),onSaved:(s,r,a,c,d)=>{if(e.guide&&!this.guides.some(u=>u.id===e.guide?.id)){r&&this.transport.postAction({kind:"annotations_removed",ids:[r]}),this.popoverEl===s&&this.closePopover();return}let l=this.pins.length+1;this.pins.push({id:r??`pin-${Date.now()}-${l}`,num:l,kind:e.kind,x:c,y:d,rect:e.rect,guideId:e.guide?.id,comment:a,element:e.summary?.element??e.title}),e.guide&&(e.guide.draftComment=void 0),this.popoverEl===s&&this.closePopover(),this.renderPinsAndGuides(),e.guide&&this.syncGuides()}});this.shadow.appendChild(i),this.popoverEl=i,this.popoverGuideId=e.guide?.id??null,this.popoverTextarea=o,o.focus(),requestAnimationFrame(()=>o.focus())}isConnected(){return this.host.isConnected}destroy(){this.destroyed=!0,this.guideSyncRetryTimer!==null&&(window.clearTimeout(this.guideSyncRetryTimer),this.guideSyncRetryTimer=null),this.clearGuideReopenTimer(),this.activeGuideDragCleanup?.(),this.transport.destroy(),this.setAnimationsPaused(!1),this.onWindowKeyDown&&(window.removeEventListener("keydown",this.onWindowKeyDown),this.onWindowKeyDown=null),this.onWindowKeyUp&&(window.removeEventListener("keyup",this.onWindowKeyUp),this.onWindowKeyUp=null),this.host.remove();let e=window;e.__TROUPE_ANNOTATE_INSTANCE__===this&&(delete e.__TROUPE_ANNOTATE_INSTANCE__,delete e.__TROUPE_ANNOTATE__)}};function F(n){let e=n;return typeof e=="object"&&e!==null&&typeof e.isConnected=="function"&&typeof e.destroy=="function"&&typeof e.dispatch=="function"}function S(n){let e=window,t=e.__TROUPE_ANNOTATE_INSTANCE__;if(F(t)){if(t.isConnected())return t.setBridgeNonce(n),t;t.destroy()}let i=new A(n);return e.__TROUPE_ANNOTATE_INSTANCE__=i,e.__TROUPE_ANNOTATE__={dispatch:o=>i.dispatch(o),drain:()=>i.drainOutbox(),mounted:()=>i.isConnected(),unmount:()=>i.destroy()},e.TermulAgentation={mount:()=>{S(n).dispatch({type:"set_active",active:!0})},unmount:()=>e.__TROUPE_ANNOTATE_INSTANCE__?.destroy()},i}function Z(){if(typeof document>"u")return;let n=typeof __troupeBridgeNonce=="string"?__troupeBridgeNonce:void 0;document.readyState==="loading"?document.addEventListener("DOMContentLoaded",()=>{S(n)}):S(n)}Z();return Y(J);})();
