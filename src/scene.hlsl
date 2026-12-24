cbuffer Frame : register(b0) {
 float2 size;float t,exposure;
 float4 season;
 float night,mistAlpha,damp,pack;
 float kind,level,wind,residue;
 float blue,glow;float2 moon;
 float fraction,rotation,frame,rainbow;
 float gold,noon,morning,heat;
 float cover,fog,flies,botanical;
 float flash,drift;float2 viewport;
 float hasField,hasSky,legacy,covered;
 float wet,glassOpacity;
}
Texture2D summer,spring,autumn,winter,white,mist,dark,terrain,sky,atlas;
SamplerState s;
float4 vs(uint id:SV_VertexID):SV_Position{return float4(id==2?3:-1,id==1?3:-1,0,1);}
float hash(float2 p){
 float3 a=frac(p.xyx*float3(.1031,.103,.0973));
 a+=dot(a,a.yzx+33.33);
 return frac((a.x+a.y)*a.z);
}
float skyWeight(float2 uv){
 if(hasSky)return sky.SampleLevel(s,uv,0).r;
 if(legacy)return 1-terrain.SampleLevel(s,uv,0).r;
 return 0;
}

float digit(float2 p,float value){
 static const int bits[10]={31599,11415,29671,29647,23497,31183,31215,29257,31727,31695};
 int2 c=floor(p);
 if(any(c<0)||c.x>=3||c.y>=5)return 0;
 return (bits[(int)value%10]>>(14-c.x-3*c.y))&1;
}

float2 crop(float2 screen){
 float aspect=size.x/size.y*.5625;
 // Match the centred Web cover scale without pointer parallax.
 return .5+(screen-.5)*min(1,float2(aspect,1/aspect))/1.035;
}
float localSnow(float2 uv){
 float4 field=terrain.SampleLevel(s,uv,0);
 if(field.r==0)return 0;
 float d=round(pack*500)/500,bend=d*(1-d),thawAt=d-.12*bend;
 float coat=1-pow(abs(1-d-bend*(-.20+.055*(field.b*255-128)/128)),1.36);
 float softness=.82-.38*smoothstep(.53,.98,uv.y);
 float islands=lerp(smoothstep(-.014,.014,thawAt-field.g),thawAt,softness);
 float thaw=kind<9||kind>12;
 float a=d>=1?1:lerp(coat,islands,thaw);
 if(!legacy)return a*field.r;
 float depth=field.a;
 float partial=thaw*(1-smoothstep(.72,1,d));
 float compatible=smoothstep(.025,.095,depth)*lerp(1,smoothstep(.086,.25,depth),partial);
 return a*lerp(1,compatible,round(16*smoothstep(.1,.8,night))/16);
}
float snowMask(float2 uv){
 float coverage=pack;
 [branch]if(hasField)coverage=localSnow(uv);
 [branch]if(hasSky){
  // Fade the daylight snow photo into the landscape below the skyline.
  float land=1-sky.SampleLevel(s,uv,0).r;
  float distant=1-sky.SampleLevel(s,uv,7).r;
  coverage*=land*lerp(1,smoothstep(.50,1,distant),night);
 }
 return coverage;
}
float4 tint(float3 rgb,float alpha,float warm,float cool){
 warm+=max(0,heat-.5)*.23;
 cool+=max(0,.5-heat)*.24;
 float a=alpha+warm+cool;
 float3 sunset=morning?float3(255,184,151):float3(255,139,82);
 return float4(round((rgb*alpha+sunset*warm+float3(45,83,165)*cool)/a)*a/255,a);
}
float cloudAmount(){
 float m=max(fog,max(.30*damp*damp,smoothstep(0,1,cover)*(.56+.34*damp)));
 return saturate(m);
}
// engine.js updateWallpaper: layer order and premultiplied CSS gradient.
float3 background(float2 screen){
 float2 uv=crop(screen);
 float3 c=summer.SampleLevel(s,uv,0).rgb;
 c=lerp(c,winter.SampleLevel(s,uv,0).rgb,season.w);
 c=lerp(c,spring.SampleLevel(s,uv,0).rgb,season.y);
 c=lerp(c,autumn.SampleLevel(s,uv,0).rgb,season.z);
 c=lerp(c,mist.SampleLevel(s,uv,0).rgb,mistAlpha);
 c=lerp(c,dark.SampleLevel(s,uv,0).rgb,night);
 [branch]if(pack>0)c=lerp(c,white.SampleLevel(s,uv,0).rgb*(1-.72*night),snowMask(uv));
 float cloud=cloudAmount(),bare=season.w*(1-season.y)*(1-season.z);
 float direct=(1-covered)*(1-smoothstep(0,1,cloud));
 float warmth=(glow*.22+gold*.15)*direct*(1+.15*season.z-.08*bare);
 float cold=blue*(1-.45*cloud);
 float4 top=tint(float3(18,38,68),.22-night*.07+cloud*.06,warmth*.32,cold*.25);
 float4 mid=tint(float3(20,39,66),.16-night*.04+cloud*.05,warmth,cold*.13);
 float4 low=tint(float3(10,24,46),.14+night*.05,warmth*.06,cold*.06);
 float y=.5+(screen.y-.5)/1.035;
 float4 tone=y<.48?lerp(top,mid,y/.48):lerp(mid,low,(y-.48)/.52);
 c=c*(1-tone.a)+tone.rgb;
 float brightness=lerp(.94+.09*noon-.03*bare-cloud*lerp(.07,.13,wet)+warmth*.4,
 .98-.15*max(season.y,max(season.z,season.w))*(1-pack)-.08*pack-cloud*lerp(.14,.23,wet)*(1-.65*pack),night)-.06*cold;
 c=saturate(c*brightness*lerp(1,.88,covered));
 c=saturate(lerp(dot(c,float3(.213,.715,.072)),c,1.04-.23*cloud-.08*night+warmth*.32));
 return saturate((.5+(c-.5)*lerp(1,.90,covered))*exposure);
}
float density(float2 p){
 float v=0;
 [unroll]for(int i=8;i<=128;i*=2){
 float2 m=float2(i,i/2),q=p*m-.5,f=saturate(frac(q));
 float2 a=floor(q),b=a+1;
 a.x=frac(a.x/i)*i;b.x=frac(b.x/i)*i;
 a.y=clamp(a.y,0,i/2-1);b.y=clamp(b.y,0,i/2-1);
 float n=lerp(lerp(hash(a),hash(float2(b.x,a.y)),f.x),lerp(hash(float2(a.x,b.y)),hash(b),f.x),f.y);
 v=lerp(v,n,i==8?1:.39*pow(16./i,.60));
 }
 return v*255;
}
float3 air(float3 c,float2 screen){
 float2 uv=crop(screen);
 float visible=skyWeight(uv);
 float3 base=c;
 [branch]if((cover>.01||night>.01)&&visible>0){
 if(kind==0&&night>.01&&fraction>=.001){
 float r=max(9,min(viewport.x,viewport.y)*.021);
 float2 b=(screen-moon)*viewport/r;
 float m=length(b),a=night*(1-cover)*.92;
 c=lerp(c,float3(182,213,255)/255,a*fraction*.3*saturate((6-m)/5));
 b=float2(dot(b,float2(cos(rotation),sin(rotation))),dot(b,float2(-sin(rotation),cos(rotation))));
 float lit=saturate(.5+r*(b.x-(1-2*fraction)*sqrt(saturate(1-b.y*b.y))));
 c=lerp(c,float3(236,245,255)/255,a*lit*saturate(.5+r*(1-m)));
 }
 float horizon=max(.18,.5-max(1,size.x/size.y*.5625)*.05);
 if(cover>.01&&screen.y<horizon){
 float2 q=float2(frac((screen.x*viewport.x-drift)/ceil(max(viewport.x,viewport.y*1.45))),screen.y/horizon);
 float d=density(q);
 float shade=245-95*cover-(d-128)*.68+(density(q-float2(0,.0125))-d)*.8;
 float alpha=224./255*smoothstep(0,54,d-181+122*cover)*(1-smoothstep(.44,1,q.y));
 c=lerp(c,saturate((lerp(shade,shade*.31-7,night)+float3(0,10,21))/255),.92*alpha*min(1,cover*3)*lerp(.76-.30*night,.24,smoothstep(.95,1,cover)));
 }
 }
 return lerp(base,c,visible);
}
float4 ps(float4 pos:SV_Position):SV_Target{
 float2 screen=pos.xy/size;
 float2 p=(screen-.5)*float2(size.x/size.y,1);
 float3 c=air(background(screen),screen);
 float direct=(1-covered)*(1-smoothstep(0,1,cloudAmount()));
 float sunFactor=direct*(1-night)*(.64+.36*noon);
 float twilight=(glow+gold*.38)*direct;
 if(sunFactor>.01&&twilight>.02){
 float4 peak=morning?float4(255,206,168,.18):float4(255,178,122,.22);
 float4 end=float4(255,164,120,.07);
 float4 dg=screen.y<.42?lerp(float4(end.rgb,0),peak,screen.y/.42):screen.y<.60?lerp(peak,end,(screen.y-.42)/.18):float4(end.rgb,.07*(1-screen.y)/.4);
 c=lerp(c,dg.rgb/255,dg.a*twilight*.92);
 }
 if(rainbow>.08&&sunFactor>.01){
 float2 delta=(screen-float2(.76,.58))*size;
 float u=(length(delta)/(min(size.x,size.y)*.54)-.89)/.22;
 float angle=atan2(delta.y,delta.x);
 static const float4 stops[7]={float4(155,130,245,0),float4(145,155,255,.55),float4(115,215,255,.75),float4(150,245,185,.8),float4(255,242,155,.85),float4(255,178,135,.72),float4(255,130,130,0)};
 if(angle> -2.953&&angle< -.565&&u>0&&u<1){
 float x=u<.18?u/.18:u>.82?5+(u-.82)/.18:1+(u-.18)/.16;
 int i=min(5,(int)x);
 float4 band=lerp(stops[i],stops[i+1],x-i);
 c=lerp(c,band.rgb/255,.92*band.a*.15*rainbow*sunFactor*(.9+.1*sin(t*.25)));
 }}
 if(flash>.004&&screen.y<.62){
 float d=length((screen-float2(.72,.10))*size)/(.68*size.x);
 c=lerp(c,lerp(float3(225,240,255),float3(180,210,248),saturate(d/.55))/255,flash*.92*lerp(1,.42,saturate(d/.55))*saturate((1-d)/.45));
 }
 if(frame>=0){
 float2 q=(screen-float2(.44,.46))*100;
 if(all(q>=-1)&&q.x<25&&q.y<6){
 float v=floor(frame/pow(10,5-clamp(floor(q.x/4),0,5)));
 c=.04+.94*digit(float2(q.x-4*floor(q.x/4),q.y),v);
 }
 if(length(p-float2(.36*sin(t),.16))<.032)c=float3(1,.38,.09);
 }
 return float4(c,1);
}
struct Sprite {float4 rect;float4 meta;};
cbuffer Batch : register(b1) {Sprite sprites[2048];}
struct Vertex {float4 pos:SV_Position;float2 q:TEXCOORD0;float4 meta:TEXCOORD1;float2 dim:TEXCOORD2;};
Vertex spriteVS(uint id:SV_VertexID,uint idx:SV_InstanceID){
 Sprite a=sprites[idx];
 Vertex v;
 v.q=float2(id==1||id==2||id==4?1:-1,id==0||id==1||id==3?-1:1);
 v.meta=a.meta;v.dim=a.rect.zw;
 float2 d=v.q*v.dim*.5;
 float sn=sin(v.meta.x),cs=cos(v.meta.x);
 float2 uv=(a.rect.xy+float2(cs*d.x-sn*d.y,sn*d.x+cs*d.y))/viewport-.5;
 if(a.meta.y>=0)uv*=1.035; // The Web glass shares the photo transform.
 v.pos=float4(uv*float2(2,-2),0,1);
 return v;
}
float4 spritePS(Vertex v):SV_Target{
 float2 q=v.q;
 float tile=v.meta.y,a=v.meta.z,k=v.meta.w,r=length(q);
 float2 screen=v.pos.xy/size;
 [branch]if(tile>=0){
 float2 tc=float2(fmod(tile,4),floor(tile*.25))*.25+.125+q*.121;
 float diameter=max(1,min(v.dim.x*size.x/viewport.x,v.dim.y*size.y/viewport.y)*1.035);
 float4 normal=atlas.SampleLevel(s,tc,log2(247.808/diameter));
 clip(normal.a-.02);
 float2 n=normal.rg*2-1;
 float sn=sin(v.meta.x),cs=cos(v.meta.x);
 float2 rn=float2(n.x*cs-n.y*sn,n.x*sn+n.y*cs);
 float3 col=background(clamp(screen-rn*float2(size.y/size.x,1)*k*1.035,.002,.998));
 float rim=smoothstep(.5,.98,length(rn));
 float bottom=smoothstep(.12,.95,rn.y),top=smoothstep(.12,.95,-rn.y);
 col*=1+bottom*.20-top*.18;
 col+=float3(.84,.92,1)*bottom*rim*.21-float3(.04,.08,.14)*top*rim*.06;
 // A narrow reflection breaks up on subpixel beads. Widen only the small glints.
 float focus=smoothstep(4,15,diameter);
 float spec=pow(saturate(dot(normalize(float3(rn,max(.05,normal.b*2-1))),normalize(float3(-.34,-.52,.78)))),lerp(12,42,focus));
 col+=float3(.95,.98,1)*spec*lerp(.40,.62,focus)+float3(.82,.90,1)*flash*(.25+rim*.55);
 // Mirror WebGL SRC_ALPHA on transparent glass, then fade the entire glass layer.
 float opacity=normal.a*a;
 float glass=(kind>=5&&kind<=8) || residue==0 ? 1 : saturate(residue*1.6);
 return float4(col*opacity,opacity*opacity*glass*glassOpacity);
 }
 // The foreground bokeh is on the separate, full-opacity surface canvas.
 if(tile!=-3)a*=.92;
 if(tile==-1){
 bool tail=q.y<.04;
 float width=k*(tail?.58:1);
 float aa=min(width,saturate(.5+(width-abs(q.x)*v.dim.x)*.5));
 return float4((tail?float3(220,236,255):float3(235,246,255))/255,a*aa*(tail?.38:1));
 }
 if(tile==-2||tile==-3||tile==-4){
 bool misty=tile==-4;
 // Keep small flakes legible against the sharper native background.
 if(tile==-2){
 float mid=smoothstep(4,7,v.dim.x);
 r*=lerp(.90,.95,mid);
 a=min(1,a*lerp(1.12,1.06,mid));
 }
 float4 values=misty?float4(.30,.15,.04,0):tile==-2?float4(.96,.72,.18,0):float4(.50,.28,.05,0);
 float2 stops=misty?float2(.38,.72):tile==-2?float2(.42,.75):float2(.45,.82);
 float u=saturate(r/stops.x),w=saturate((r-stops.x)/(stops.y-stops.x));
 float alpha=lerp(lerp(values.x,values.y,u),values.z,w)*saturate((1-r)/(1-stops.y));
 float3 c=misty?lerp(lerp(float3(228,238,248),float3(214,228,242),u),float3(195,214,234),w):lerp(lerp(float3(255,255,255),float3(242,248,255),u),float3(230,242,255),w);
 return float4(c/255,alpha*a);
 }
 if(tile==-5)return float4(float3(225,240,255)/255,a*saturate(.9-abs(r-1)*v.dim.y*.5));
 if(tile==-6||tile==-11){
 float2 uv=crop(screen);
 a*=skyWeight(uv);
 return float4(float3(232,244,255)/255,a*(tile==-6?saturate(.5+(1-r)*v.dim.x*.5):(.5+.5*q.x)));
 }
 if(tile==-7)return float4(lerp(float3(240,255,195),float3(190,245,130),saturate(r/.35))/255,a*lerp(.88,.36,saturate(r/.35))*saturate((1-r)/.65));
 if(tile==-8)return float4(float3(255,246,220)/255,a*lerp(.78,.26,saturate(r/.45))*saturate((1-r)/.55));
 if(tile==-12)return float4(float3(18,36,60)/255,a*lerp(lerp(1,.55,saturate(r/.42)),.14,saturate((r-.42)/.34))*saturate((1-r)/.24));
 static const float3 palette[7]={float3(255,224,234),float3(255,238,243),float3(252,206,222),float3(222,154,66),float3(204,102,48),float3(182,68,48),float3(176,130,72)};
 float3 paint=palette[(int)k]/255;
 float opacity= k==1?.9:k==2||k==6?.84:k==5?.86:.88;
 float2 u=float2(q.x,abs(q.y));
 bool petal=tile==-9;
 float shape=0;
 if(!petal&&(k==3||k==5)){
 // Upper half of the Web maple polygon, mirrored across its vein.
 static const float2 path[7]={float2(-.82,0),float2(-.45,.22),float2(-.62,.62),float2(-.12,.48),float2(.18,.92),float2(.34,.36),float2(1.02,0)};
 [unroll]for(int j=0;j<6;j++){
 float2 edge=path[j+1]-path[j],d=u-path[j];
 if((path[j].y>u.y)!=(path[j+1].y>u.y)&&d.x<edge.x*d.y/edge.y)shape=1-shape;
 }
 }else{
 float2 a0=petal?float2(-.85,0):float2(-1,0);
 float2 a1=petal?float2(-.45,.72):float2(-.52,.68);
 float2 a2=petal?float2(.48,.74):float2(.28,.76);
 float2 a3=petal?float2(.92,.14):float2(1,0);
 float lo=0,hi=1;
 [unroll]for(int j=0;j<7;j++){
 float z=(lo+hi)*.5;
 float2 g=lerp(a1,a2,z);
 float2 pt=lerp(lerp(lerp(a0,a1,z),g,z),lerp(g,lerp(a2,a3,z),z),z);
 if(pt.x<u.x)lo=z;else hi=z;
 shape=saturate(.5+(pt.y-u.y)*v.dim.y*.5);
 }
 if(petal){
 shape*=step(-.85,u.x)*step(u.x,min(.92,.68+u.y*.24/.14));
 float d=saturate((length(q+float2(.2,0))-.1)/.9);
 paint=lerp(lerp(float3(255,250,252)/255,paint,saturate(d/.65)),float3(244,198,212)/255,saturate((d-.65)/.35));
 opacity=lerp(lerp(.94,opacity,saturate(d/.65)),.78,saturate((d-.65)/.35));
 }
 }
 if(!petal&&u.x<.76)paint=lerp(paint,float3(62,26,10)/255,.36*saturate(.875-u.y*v.dim.x*.5));
 return float4(paint,a*opacity*shape);
}
