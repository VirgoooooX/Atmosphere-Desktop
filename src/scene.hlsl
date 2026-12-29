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
 float wet,glassOpacity,richSnow,hasSnowSky;
 float hasDepth,depthMix,hasDepthA,hasDepthB;
}
// Preserve the nine historical slots and particle atlas t9 for format 1/2 packs.
Texture2D summer:register(t0),spring:register(t1),autumn:register(t2),winter:register(t3),
 white:register(t4),mist:register(t5),dark:register(t6),terrain:register(t7),sky:register(t8),atlas:register(t9);
Texture2D thinSnow:register(t10),mediumSnow:register(t11),overcastSnow:register(t12),nightSnow:register(t13);
Texture2D thinOvercast:register(t14),mediumOvercast:register(t15),thinNight:register(t16),mediumNight:register(t17);
Texture2D overcastClear:register(t18),winterCloud:register(t19),winterNight:register(t20),snowSky:register(t21);
Texture2D<float> sceneDepth:register(t22),sceneDepthB:register(t23);
// Final pass on the settings swap chain only. Black is the transparent
// background of the DirectWrite control surface. Keep particles below it.
Texture2D controls:register(t24);
// Steady-state screen-resolution pre-composited background (10-bit RGB).
Texture2D cachedBg:register(t25);
float4 previewPS(float4 pos:SV_Position):SV_Target {
 float3 c=controls.Load(int3(pos.xy,0)).bgr;
 float fade=smoothstep(.50,1.,pos.y/size.y)*.69;
 float transition=saturate(-1.-frame)*.24;
 float coverage=1.;
 if(c.r<c.g && c.g<c.b && c.b<.44){
   coverage=saturate(c.b/.36);
   c/=max(.001,coverage);
 }
 // Neutral white labels are antialiased against black.
 if(max(abs(c.r-c.g),abs(c.b-c.g))<.012) {coverage=c.g;c=1.;}
 float a=coverage+(fade+transition*(1.-fade))*(1.-coverage);
 float3 tint=lerp(float3(.025,.065,.14),float3(.95,.97,1.),transition);
 float3 bg=tint*fade+float3(.95,.97,1.)*transition*(1.-fade);
 return float4((c*coverage+bg*(1.-coverage))/max(.001,a),a);
}
SamplerState s;
float4 vs(uint id:SV_VertexID):SV_Position{return float4(id==2?3:-1,id==1?3:-1,0,1);}
float hash(float2 p){
 float3 a=frac(p.xyx*float3(.1031,.103,.0973));
 a+=dot(a,a.yzx+33.33);
 return frac((a.x+a.y)*a.z);
}
float skyWeight(float2 uv){
 float visible=0;
 if(hasSky){
  visible=sky.SampleLevel(s,uv,0).r;
  // Conservative intersection while the geometry transitions.
  [branch]if(hasSnowSky&&pack>0){
   float snowySky=snowSky.SampleLevel(s,uv,0).r;
   visible=pack>=1?snowySky:min(visible,snowySky);
  }
 }else if(legacy)visible=1-terrain.SampleLevel(s,uv,0).r;
 return visible;
}

float digit(float2 p,float value){
 static const int bits[10]={31599,11415,29671,29647,23497,31183,31215,29257,31727,31695};
 int2 c=floor(p);
 if(any(c<0)||c.x>=3||c.y>=5)return 0;
 return (bits[(int)value%10]>>(14-c.x-3*c.y))&1;
}

float2 crop(float2 screen){
 float aspect=size.x/size.y*.5625;
 float2 scale=min(1,float2(aspect,1/aspect));
 // Match Windows Fill: no overscan, centred horizontally, 1/3 top / 2/3 bottom vertically.
 return float2(.5,1./3.)+(screen-float2(.5,1./3.))*scale;
}
float localSnow(float2 uv){
 float4 field=terrain.SampleLevel(s,uv,0);
 if(field.r==0)return 0;
 float d=round(saturate(pack)*500)/500,bend=d*(1-d);
 // Legacy packs retain their original accumulation curve, reversed for melt.
 float coat=1-pow(abs(1-d-bend*(-.20+.055*(field.b*255-128)/128)),1.36);
 float a=d>=1?1:coat;
 if(!legacy)return a*field.r;
 float compatible=smoothstep(.025,.095,field.a);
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
// Authored scene lighting is a separate axis from snow thickness.
float authoredCloud(){ return saturate(max(covered,smoothstep(.10,.50,mistAlpha))); }
float3 weatherImage(Texture2D sunny,Texture2D cloudy,Texture2D evening,float2 uv,float cloud){
 float3 c=float3(0,0,0);
 [branch]if(night>=.999)c=evening.SampleLevel(s,uv,0).rgb;
 else {
  [branch]if(cloud>=.999)c=cloudy.SampleLevel(s,uv,0).rgb;
  else {
   c=sunny.SampleLevel(s,uv,0).rgb;
   [branch]if(cloud>0.001)c=lerp(c,cloudy.SampleLevel(s,uv,0).rgb,cloud);
  }
  [branch]if(night>.001)c=lerp(c,evening.SampleLevel(s,uv,0).rgb,night);
 }
 return c;
}
float3 authoredSnowStage(int stage,float2 uv,float cloud){
 float3 result=float3(0,0,0);
 [branch]if(stage==1)result=weatherImage(thinSnow,thinOvercast,thinNight,uv,cloud);
 else if(stage==2)result=weatherImage(mediumSnow,mediumOvercast,mediumNight,uv,cloud);
 else result=weatherImage(white,overcastSnow,nightSnow,uv,cloud);
 return result;
}
// Four true physical depth anchors; exactly the same continuous path both ways.
// Old G/B masks are still accepted in existing packages, but never drive visibility.
float3 authoredSnow(float3 bare,float2 uv,float cloud){
 float amount=saturate(pack);
 float3 result=bare;
 [branch]if(amount>=1)result=authoredSnowStage(3,uv,cloud);
 else if(amount>0){
  [branch]if(amount<=.25)result=lerp(bare,authoredSnowStage(1,uv,cloud),amount/.25);
  else if(amount<=.5)result=lerp(authoredSnowStage(1,uv,cloud),authoredSnowStage(2,uv,cloud),(amount-.25)/.25);
  else result=lerp(authoredSnowStage(2,uv,cloud),authoredSnowStage(3,uv,cloud),(amount-.5)/.5);
 }
 return result;
}
// engine.js updateWallpaper: layer order and premultiplied CSS gradient.
float3 baseSeason(float2 uv){
 // Do not discard an earlier source for a weight of exactly one: keeping
 // the original lerp evaluation avoids RGBA8 rounding changes at endpoints.
#ifdef ATMOSPHERE_FULL_MIX
 float3 c=summer.SampleLevel(s,uv,0).rgb;
 c=lerp(c,winter.SampleLevel(s,uv,0).rgb,season.w);
 c=lerp(c,spring.SampleLevel(s,uv,0).rgb,season.y);
 c=lerp(c,autumn.SampleLevel(s,uv,0).rgb,season.z);
 return c;
#else
 [branch]if(season.z>=.999)return autumn.SampleLevel(s,uv,0).rgb;
 [branch]if(season.y>=.999&&season.z==0)return spring.SampleLevel(s,uv,0).rgb;
 float3 c=summer.SampleLevel(s,uv,0).rgb;
 [branch]if(season.w!=0)c=lerp(c,winter.SampleLevel(s,uv,0).rgb,season.w);
 [branch]if(season.y!=0)c=lerp(c,spring.SampleLevel(s,uv,0).rgb,season.y);
 [branch]if(season.z!=0)c=lerp(c,autumn.SampleLevel(s,uv,0).rgb,season.z);
 return c;
#endif
}
float3 legacyBackground(float2 uv,float2 screen){
 float3 c=baseSeason(uv);
#ifdef ATMOSPHERE_FULL_MIX
 c=lerp(c,mist.SampleLevel(s,uv,0).rgb,mistAlpha);
 c=lerp(c,dark.SampleLevel(s,uv,0).rgb,night);
#else
 [branch]if(mistAlpha!=0)c=lerp(c,mist.SampleLevel(s,uv,0).rgb,mistAlpha);
 [branch]if(night!=0)c=lerp(c,dark.SampleLevel(s,uv,0).rgb,night);
#endif
 [branch]if(pack>0)c=lerp(c,white.SampleLevel(s,uv,0).rgb*(1-.72*night),snowMask(uv));
 float cloud=cloudAmount(),bare=season.w*(1-season.y)*(1-season.z);
 float direct=(1-covered)*(1-smoothstep(0,1,cloud));
 float warmth=(glow*.22+gold*.15)*direct*(1+.15*season.z-.08*bare);
 float cold=blue*(1-.45*cloud);
 float4 top=tint(float3(18,38,68),.22-night*.07+cloud*.06,warmth*.32,cold*.25);
 float4 mid=tint(float3(20,39,66),.16-night*.04+cloud*.05,warmth,cold*.13);
 float4 low=tint(float3(10,24,46),.14+night*.05,warmth*.06,cold*.06);
 float y=screen.y;
 float4 tone=y<.48?lerp(top,mid,y/.48):lerp(mid,low,(y-.48)/.52);
 c=c*(1-tone.a)+tone.rgb;
 float brightness=lerp(.94+.09*noon-.03*bare-cloud*lerp(.07,.13,wet)+warmth*.4,
 .98-.15*max(season.y,max(season.z,season.w))*(1-pack)-.08*pack-cloud*lerp(.14,.23,wet)*(1-.65*pack),night)-.06*cold;
 c=saturate(c*brightness*lerp(1,.88,covered));
 c=saturate(lerp(dot(c,float3(.213,.715,.072)),c,1.04-.23*cloud-.08*night+warmth*.32));
 return saturate((.5+(c-.5)*lerp(1,.90,covered))*exposure);
}
// Rich pack uses actual authored lighting and depths instead of legacy global image tints.
// Branch by uniform weather/depth to avoid sampling 18 textures per pixel; settled endpoints need only one.
float3 richBackground(float2 uv){
 float cloud=authoredCloud();
 float3 c=0;
 [branch]if(pack>=1)c=authoredSnowStage(3,uv,cloud);
 else if(pack==.5)c=authoredSnowStage(2,uv,cloud);
 else if(pack==.25)c=authoredSnowStage(1,uv,cloud);
#ifndef ATMOSPHERE_FULL_MIX
 else if(pack>.25)c=authoredSnow(c,uv,cloud);
#endif
 else {
  bool activeSnow=(pack>0 || (kind>=9 && kind<=12));
  // Model uses winter as a substrate under autumn/spring; compute its final visible weight.
  float ww=activeSnow?1:saturate(season.w*(1-season.y)*(1-season.z));
  // Natural winter vegetation even if custom snow scene was explicitly set to summer.
  [branch]if(ww>=.999)c=winter.SampleLevel(s,uv,0).rgb;
  else c=baseSeason(uv);
  [branch]if(cloud>.001){
   float3 cloudy=0;
   if(ww>=.999)cloudy=winterCloud.SampleLevel(s,uv,0).rgb;
   else {
    cloudy=overcastClear.SampleLevel(s,uv,0).rgb;
    [branch]if(ww>.001)cloudy=lerp(cloudy,winterCloud.SampleLevel(s,uv,0).rgb,ww);
   }
   c=lerp(c,cloudy,cloud);
  }
  [branch]if(kind==4 && ww<.999)c=lerp(c,mist.SampleLevel(s,uv,0).rgb,saturate(max(fog,mistAlpha))*(1-ww));
  [branch]if(night>.001){
   float3 evening=0;
   if(ww>=.999)evening=winterNight.SampleLevel(s,uv,0).rgb;
   else {
    evening=dark.SampleLevel(s,uv,0).rgb;
    [branch]if(ww>.001)evening=lerp(evening,winterNight.SampleLevel(s,uv,0).rgb,ww);
   }
   c=lerp(c,evening,night);
  }
  c=authoredSnow(c,uv,cloud);
 }
 float twilight=saturate((glow+gold*.35)*(1-night)*(1-cloud));
 float3 lightTint=morning?float3(1.06,1.01,.93):float3(1.075,.99,.91);
 return saturate(lerp(c,c*lightTint,twilight*.65)*exposure);
}
float3 background(float2 screen){
#ifdef ATMOSPHERE_CACHED_BG
 return cachedBg.SampleLevel(s,screen,0).rgb;
#else
 float2 uv=crop(screen);
 float3 result=0;
 [branch]if(richSnow)result=richBackground(uv);
 else result=legacyBackground(uv,screen);
 return result;
#endif
}
float4 bgPS(float4 pos:SV_Position):SV_Target{
 return float4(background(pos.xy/size),1);
}
static const float2x2 CLOUD_ROT=float2x2(.8,.6,-.6,.8);
float2 grad2(float2 p){
 float3 a=frac(p.xyx*float3(.1031,.1030,.0973));
 a+=dot(a,a.yzx+33.33);
 float2 g=frac((a.xx+a.yz)*a.zy)*2.-1.;
 return normalize(g+1e-5);
}
// C2-continuous 2D Perlin gradient noise in [0, 1] (zero boxy plateaus, zero grid creases).
float perlin2(float2 p){
 float2 i=floor(p),f=frac(p);
 float2 u=f*f*f*(f*(f*6.-15.)+10.);
 float a=dot(grad2(i),f);
 float b=dot(grad2(i+float2(1,0)),f-float2(1,0));
 float c=dot(grad2(i+float2(0,1)),f-float2(0,1));
 float d=dot(grad2(i+float2(1,1)),f-float2(1,1));
 return lerp(lerp(a,b,u.x),lerp(c,d,u.x),u.y)*.7071+.5;
}
float shellHit(float dy,float r,float h){
 float b=r*dy;
 return sqrt(b*b+2.*r*h+h*h)-b;
}
// Fast 2-octave macro weather field for distant shadow taps.
float cloudMacro2(float2 p,float evolve){
 float n0=perlin2(p*.68+float2(1.7,5.2)+evolve*.06);
 float2 q1=mul(CLOUD_ROT,p*1.46)+float2(n0,-.6*n0)*.18;
 float n1=perlin2(q1+float2(8.3,2.9)-evolve*.05);
 return n0*.60+n1*.40;
}
// 4-octave mid-detail field for near/mid directional puff self-shadowing.
float cloudMid4(float2 p,float evolve){
 float n0=perlin2(p*.68+float2(1.7,5.2)+evolve*.06);
 float2 q1=mul(CLOUD_ROT,p*1.46)+float2(n0,-.6*n0)*.18;
 float n1=perlin2(q1+float2(8.3,2.9)-evolve*.05);
 float2 q2=mul(CLOUD_ROT,q1*2.08);
 float n2=perlin2(q2+float2(3.4,8.9)+evolve*.09);
 float2 q3=mul(CLOUD_ROT,q2*2.06);
 float n3=perlin2(q3+float2(9.2,2.1)-evolve*.11);
 return n0*.455+n1*.275+n2*.165+n3*.105;
}
// Full 7-octave Kolmogorov-spectrum Perlin cloud field (distance-filtered for zero shimmer).
// Pure smooth gradient noise with gentle macro drift yields real fluffy cumulus & wispy fringes.
float cloudField(float2 p,float lod,float evolve,float thresh){
 float n0=perlin2(p*.68+float2(1.7,5.2)+evolve*.06);
 float2 q1=mul(CLOUD_ROT,p*1.46)+float2(n0,-.6*n0)*.18;
 float n1=perlin2(q1+float2(8.3,2.9)-evolve*.05);
 float macro=n0*.60+n1*.40;
 // Early skip fine octaves in wide open clear sky.
 if(macro<thresh-.24)return macro*.85;
 float2 q2=mul(CLOUD_ROT,q1*2.08);
 float n2=perlin2(q2+float2(3.4,8.9)+evolve*.09);
 float2 q3=mul(CLOUD_ROT,q2*2.06);
 float n3=perlin2(q3+float2(9.2,2.1)-evolve*.11);
 float w0=.41,w1=.245,w2=.145,w3=.092;
 float w4=.056*lod,w5=.033*lod*lod,w6=.019*lod*lod;
 float sum=n0*w0+n1*w1+n2*w2+n3*w3;
 float norm=w0+w1+w2+w3;
 if(lod>.06){
  float2 q4=mul(CLOUD_ROT,q3*2.05);
  float n4=perlin2(q4+float2(5.6,11.4)+evolve*.15);
  sum+=n4*w4;norm+=w4;
  if(lod>.22){
   float2 q5=mul(CLOUD_ROT,q4*2.04);
   float n5=perlin2(q5+float2(1.9,6.7)-evolve*.18);
   sum+=n5*w5;norm+=w5;
   if(lod>.45){
    float2 q6=mul(CLOUD_ROT,q5*2.03);
    float n6=perlin2(q6+float2(7.3,4.1)+evolve*.22);
    sum+=n6*w6;norm+=w6;
   }
  }
 }
 return sum/norm;
}
// Delicate broken high-altitude cirrus wisps floating well above the cumulus deck.
float cirrusAlpha(float2 p,float cov,float overcast){
 float patch=smoothstep(.52,.80,perlin2(p*.30+float2(14.1,7.3)));
 if(patch<=.001)return 0.;
 float2 dir=float2(.91,.41),perp=float2(-.41,.91);
 float2 cp=float2(dot(p,dir)*.28,dot(p,perp)*.82);
 float w1=perlin2(cp*.85+float2(5.1,2.3));
 float2 wp=cp*2.15+float2(w1*1.25,-w1*.75);
 float f=perlin2(wp);
 float fine=perlin2(mul(CLOUD_ROT,wp*2.2)+float2(w1*.6,f*.6));
 float streak=f*.58+fine*.42;
 float amount=smoothstep(.08,.36,cov)*(1.-overcast*.88);
 return smoothstep(.58,.87,streak)*patch*amount*.12;
}
float3 renderClouds(float3 c,float3 skyBase,float2 screen,float2 uv){
 // Canonical 16:9 camera ray keeps cloud proportions 1:1 across 16:9, 21:9 and portrait.
 float2 ndc=float2((uv.x-.5)*(16./9.),.59-uv.y);
 float horizonFade=smoothstep(-.01,.055,ndc.y);
 if(horizonFade<=.001)return c;
 float3 rd=normalize(float3(ndc.x,max(ndc.y,.012),1.45));
 float overcast=max(covered,smoothstep(.78,1.,cover));
 float fogDamp=smoothstep(.35,.95,fog);
 float covIn=smoothstep(.01,.10,cover);
 float daylight=1.-night;
 float twi=saturate((glow*1.10+gold*.72)*daylight*(1.-overcast*.80));
 float2 windDrift=float2(drift*.0018,drift*.00035);
 float evolve=drift*.00038;
 static const float R_SKY=34.;
 float3 warmSun=morning>.5?float3(1.10,.86,.74):float3(1.14,.78,.52);
 float3 ambNight=skyBase*.86+float3(.018,.026,.044);
 float moonRim=0.;
 if(night>.01&&fraction>.01){
  float2 md=(screen-moon)*float2(size.x/size.y,1.);
  moonRim=exp(-length(md)*4.2)*night*fraction*(1.-overcast*.7);
 }
 // 1. Delicate high-altitude cirrus veil behind the cumulus deck.
 float tCirrus=shellHit(rd.y,R_SKY,2.5);
 float2 pCirrus=rd.xz*tCirrus-windDrift*.42;
 float ca=cirrusAlpha(pCirrus,cover,overcast)*horizonFade*covIn*(1.-fogDamp);
 if(ca>.001){
  float3 cirrusCol=lerp(lerp(float3(.96,.98,1.),warmSun*.96,twi*.84),ambNight+float3(.16,.22,.32)*moonRim,night);
  float aerialC=saturate((1.-exp(-max(0.,tCirrus-5.0)*.10))*.68);
  cirrusCol=lerp(cirrusCol,skyBase,aerialC);
  c=lerp(c,saturate(cirrusCol*exposure),ca);
 }
 // 2. Primary continuous 7-octave cumulus deck on curved atmosphere dome.
 // Zero UV-folding, zero raymarch pancake slicing, full Kolmogorov cloud edge detail.
 float tBase=shellHit(rd.y,R_SKY,1.0);
 float2 p=rd.xz*tBase-windDrift;
 float lod=saturate(1.-(tBase-2.2)/5.0);
 // Calibrated on 7-octave Perlin distribution (mean ~0.50, std ~0.085):
 // cover=0.25 (少云) -> ~15% airy scattered fair-weather cumulus with vast open blue sky
 // cover=0.55 (多云) -> ~35% sculpted cumulus clouds with generous open blue sky breathing room
 // cover=1.00 (阴天) -> cohesive soft layered stratocumulus overcast deck
 float thresh=lerp(.632,.350,pow(saturate(cover),1.55));
 float span=lerp(.175,.28,overcast);
 float f=cloudField(p,lod,evolve,thresh);
 float dens=saturate((f-thresh)/span);
 if(dens<=.002)return c;
 // Physical Beer-Lambert optical opacity: feathery translucent fringes, dense opaque cores.
 float cloudAlpha=1.-exp(-pow(dens,1.08)*lerp(4.6,3.0,overcast));
 // 5-step continuous directional self-shadow march along sun direction on the cloud dome.
 // In cloud-plane coords, -z is UP on screen (smaller t), -x is LEFT on screen.
 // Upper-left sun makes upper-left cauliflower crowns dazzle bright white while
 // lower-right cloud undersides naturally collect soft cool sky-blue self-shadow!
 float2 sunDir2=normalize(float2(morning>.5?-.62:-.52,lerp(-.45,-.84,saturate(noon*.85+.25))));
 float s0=cloudMid4(p+sunDir2*.022,evolve);
 float s1=cloudMid4(p+sunDir2*.060,evolve);
 float s2=cloudMid4(p+sunDir2*.135,evolve);
 float s3=cloudMacro2(p+sunDir2*.27,evolve);
 float s4=cloudMacro2(p+sunDir2*.50,evolve);
 float d0=saturate((s0-thresh)/span);
 float d1=saturate((s1-thresh)/span);
 float d2=saturate((s2-thresh)/span);
 float d3=saturate((s3-thresh+.01)/(span*1.1));
 float d4=saturate((s4-thresh+.02)/(span*1.2));
 // Crisp local cauliflower puff slope toward sun + multi-scale self-shadow extinction.
 float puffSlope=saturate(.5+(f-s0)*7.2);
 float puffDome=saturate(.5+(f-s1)*4.0);
 float od=d0*.18+d1*.28+d2*.34+d3*.32+d4*.26;
 // Dual-octave multiple scattering keeps sunlit cumulus tops gleaming white!
 float direct=max(exp(-od*1.85),exp(-od*.42)*.70);
 // Keep billowing sunlit domes bright even across wide cumulus banks, while undersides stay sculpted.
 float lit=saturate(direct*(.60+.28*puffSlope+.26*puffDome)+.16*smoothstep(.0,.38,1.-d1)+.12*puffDome*smoothstep(.15,.85,dens));
 lit=saturate(lit-dens*d2*.11);
 float3 sunCol=lerp(float3(1.01,.998,.982),warmSun,twi);
 float skyLuma=dot(skyBase,float3(.213,.715,.072));
 // Clean, luminous alpine sky-blue cloud shadow (matches sunlit snow vs shadowed snow contrast).
 float3 dayShadow=lerp(float3(.59,.68,.81),saturate(lerp(skyLuma,skyBase,.42)*.56+.43),.45);
 float3 twiShadow=float3(.45,.49,.66);
 float3 shadowCol=lerp(dayShadow,twiShadow,twi*.80);
 float3 dayCloud=lerp(shadowCol,sunCol,smoothstep(.08,.78,lit));
 // Radiant golden-hour warm glow on sunlit faces without creating outline rings.
 dayCloud+=warmSun*(saturate(lit*1.15-.15)*twi*.18*daylight);
 // Overcast deck: cohesive soft silver-grey tonal depth seamlessly matched to authored sky.
 float overShade=saturate(.44+(puffSlope-.5)*.32+(puffDome-.5)*.34+(1.-od*.58)*.42);
 float3 overCloud=skyBase*lerp(.80,1.07,overShade);
 float3 cloudCol=lerp(dayCloud,overCloud,overcast);
 // Night clouds: soft dark indigo silhouettes with subtle cool silver rim near moon.
 float nightShade=saturate(.38+.36*lit+.26*puffDome);
 float3 nightCloud=ambNight*lerp(.82,1.16,nightShade)+float3(.20,.28,.42)*moonRim*(.40+.60*lit);
 cloudCol=lerp(cloudCol,nightCloud,night);
 // Thunderstorm lightning illuminates storm cloud undersides from within.
 if(flash>.004){
  cloudCol+=float3(.80,.90,1.)*flash*(.24+.56*dens)*overcast;
 }
 // Soft photographic highlight rolloff above 0.94.
 float3 overKnee=max(0.,cloudCol-.94);
 cloudCol=cloudCol-overKnee+overKnee/(1.+overKnee*2.6);
 // Aerial perspective smoothly blends distant horizon clouds into the scene's own sky.
 float aerial=saturate((1.-exp(-max(0.,tBase-2.6)*lerp(.12,.18,overcast)))*.74);
 cloudCol=lerp(cloudCol*exposure,skyBase,aerial);
 float opacityCap=lerp(.96,.64,overcast)*lerp(1.,.82,night);
 return lerp(c,saturate(cloudCol),cloudAlpha*opacityCap*horizonFade*covIn*(1.-fogDamp*.75));
}
float3 air(float3 c,float2 screen){
#ifndef ATMOSPHERE_FULL_MIX
 [branch]if(cover<=.01 && !(kind==0 && night>.01 && fraction>=.001))return c;
#endif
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
 [branch]if(cover>.01){
  c=renderClouds(c,base,screen,uv);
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
 c=lerp(c,dg.rgb/255,dg.a*twilight*.92*skyWeight(crop(screen)));
 }
 if(rainbow>.08&&sunFactor>.01){
  // One circular arch in physical screen units, with a natural taper and thin prism band.
  // Identical background sample UV for occlusion on every monitor aspect ratio.
  float aspect=size.x/size.y;
  float2 center=float2(lerp(.50,.70,smoothstep(.8,1.55,aspect)),.66);
  float radius=.41*min(size.y,size.x*1.35);
  float thickness=.045*min(size.x,size.y);
  float2 delta=(screen-center)*size;
  float u=(length(delta)-(radius-thickness*.5))/thickness;
  float angle=atan2(delta.y,delta.x);
  float endpoint=smoothstep(-3.141593,-2.94,angle)*(1-smoothstep(-.20,0,angle));
  float visible=skyWeight(crop(screen));
  static const float4 stops[7]={
    float4(124,73,215,0),float4(111,140,255,.78),float4(54,198,255,.90),
    float4(78,230,109,.92),float4(255,235,65,.91),float4(255,145,62,.82),float4(239,69,61,0)};
  if(u>0&&u<1&&endpoint>0&&visible>0){
   float x=u<.18?u/.18:u>.82?5+(u-.82)/.18:1+(u-.18)/.16;
   int i=min(5,(int)x);
   float4 band=lerp(stops[i],stops[i+1],x-i);
   c=lerp(c,band.rgb/255,.43*band.a*rainbow*sunFactor*endpoint*visible*(.94+.06*sin(t*.25)));
  }
 }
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
cbuffer SpriteDepths : register(b2) {float4 spriteDepths[512];}
struct Vertex {float4 pos:SV_Position;float2 q:TEXCOORD0;float4 meta:TEXCOORD1;float2 dim:TEXCOORD2;nointerpolation float depth:TEXCOORD3;};
Vertex spriteVS(uint id:SV_VertexID,uint idx:SV_InstanceID){
 Sprite a=sprites[idx];
 Vertex v;
 v.q=float2(id==1||id==2||id==4?1:-1,id==0||id==1||id==3?-1:1);
 v.meta=a.meta;v.dim=a.rect.zw;
 v.depth=hasDepth?spriteDepths[idx/4][idx%4]:-1;
 float2 d=v.q*v.dim*.5;
 float sn=sin(v.meta.x),cs=cos(v.meta.x);
 float2 uv=(a.rect.xy+float2(cs*d.x-sn*d.y,sn*d.x+cs*d.y))/viewport-.5;
 v.pos=float4(uv*float2(2,-2),0,1);
 return v;
}
float depthVisibility(Texture2D<float> map,float2 uv,float particleDepth){
 uint w,h;map.GetDimensions(w,h);
 float2 p=uv*float2(w,h)-.5;
 int2 i=int2(floor(p));
 float2 f=frac(p);
 float4 values;
 [unroll]for(int j=0;j<4;j++){
  int2 q=clamp(i+int2(j&1,j>>1),int2(0,0),int2(w,h)-1);
  float z=map.Load(int3(q,0));
  // Compare four raw samples independently; never interpolate metric depth across silhouettes.
  values[j]=(z>=.999999 || particleDepth<=z+.0003)?1:0;
 }
 return lerp(lerp(values.x,values.y,f.x),lerp(values.z,values.w,f.x),f.y);
}
float4 spritePS(Vertex v):SV_Target{
 float2 q=v.q;
 float tile=v.meta.y,a=v.meta.z,k=v.meta.w,r=length(q);
 float2 screen=v.pos.xy/size;
 [branch]if(hasDepth && v.depth>0 && tile<0){
  float2 uv=crop(screen);
  // First test each anchor independently, then blend visibility in the same
  // authoredSnow weights. Missing geometry yields old unobstructed behavior
  // only for that side of the blend (never fabricate geometry).
  float va=1,vb=1;
  [branch]if(hasDepthA)va=depthVisibility(sceneDepth,uv,v.depth);
  [branch]if(depthMix>0&&hasDepthB)vb=depthVisibility(sceneDepthB,uv,v.depth);
  a*=max(lerp(va,vb,depthMix),skyWeight(uv));
  clip(a-.00001);
 }
 [branch]if(tile>=0){
 float2 tc=float2(fmod(tile,4),floor(tile*.25))*.25+.125+q*.121;
 float diameter=max(1,min(v.dim.x*size.x/viewport.x,v.dim.y*size.y/viewport.y));
 float4 normal=atlas.SampleLevel(s,tc,log2(247.808/diameter));
 clip(normal.a-.02);
 float2 n=normal.rg*2-1;
 float sn=sin(v.meta.x),cs=cos(v.meta.x);
 float2 rn=float2(n.x*cs-n.y*sn,n.x*sn+n.y*cs);
 float3 col=background(clamp(screen-rn*float2(size.y/size.x,1)*k,.002,.998));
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
 // Desktop-edge sprites are already in viewport space. Interpolate the two
 // adjacent snow heights so adjoining strips meet even at reduced scale.
 if(tile==-13){
 float h=lerp(a,k,q.x*.5+.5);
 float y=(1-q.y)*v.dim.y*.5;
 float alpha=saturate(.5+(h-y)*size.y/viewport.y)*saturate(h*1.4);
 float3 snow=lerp(float3(.64,.76,.88),float3(.995,1,1),smoothstep(0,.92,y/max(h,.01)));
 return float4(snow*lerp(1,.67,night),alpha);
 }
 if(tile==-14){
 float spec=saturate(1-length(q+float2(.32,.35))*2);
 float rim=smoothstep(.45,.94,r);
 return float4(lerp(float3(.35,.54,.71),float3(.98,1,1),saturate(spec*2+rim*.8)),a*saturate((1-r)*v.dim.y)*(.38+spec+rim*.45));
 }
 if(tile==-15){
 // Irregular facets of a small frost cluster rooted at the exposed edge.
 float y=(1-q.y)*.5;
 float x=q.x-y*(k-.5)*.45;
 float tips=max(1-abs(x)*2.7,max(.64-abs(x+.5)*1.9,.42+.35*k-abs(x-.48)*2.6));
 float ice=saturate(.5+(tips-y)*v.dim.y*size.y/viewport.y);
 return float4(lerp(float3(.65,.81,.96),float3(.97,1,1),saturate(y*1.5)),ice*a);
 }
 if(tile==-16){
 // Desktop spray and its short wet trace stop at the impact surface.
 clip(k-screen.y*viewport.y);
 float shade=1-.72*saturate((q.y-.1)*2);
 return float4(float3(244,249,251)/255*shade,a*saturate((1-dot(q,q))*1.5));
 }
 // The foreground bokeh is on the separate, full-opacity surface canvas.
 if(tile!=-3&&tile!=-9&&tile!=-10)a*=.92;
 if(tile==-1){
 bool tail=q.y<.04;
 float width=k*(tail?.58:1);
 float aa=min(width,saturate(.5+(width-abs(q.x)*v.dim.x)*.5));
 // A rain streak is translucent water, not a luminous white wire.
 float contrast=lerp(.64,.49,saturate(night));
 return float4((tail?float3(191,208,224):float3(211,225,238))/255,a*aa*(tail?.38:1)*contrast);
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
 }
 }
 if(!petal&&u.x<.76)paint=lerp(paint,float3(62,26,10)/255,.36*saturate(.875-u.y*v.dim.x*.5));
 return float4(paint,a*shape);
}
