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
 float2 flashCenter;float depthNear,depthLog;
 float singleImage,customTint,customSky,imageAspect;
 float modernScene,topSnow,cutBrightness,visualSnow;
 float4 colorSlots[7];
 float4 cellWeights[2];
 float4 latticeOffsets[13];
 float2 weatherSize;float hasWeatherMask,hasGlassMask;
 float glassMaskMode,allowFog,allowCloudShadows,_padEffects;
}
#define customCrop cellWeights[1].w
// Preserve the nine historical slots and particle atlas t9 for format 1/2 packs.
Texture2D summer:register(t0),spring:register(t1),autumn:register(t2),winter:register(t3),
 white:register(t4),mist:register(t5),dark:register(t6),terrain:register(t7),sky:register(t8),atlas:register(t9);
Texture2D thinSnow:register(t10),mediumSnow:register(t11),overcastSnow:register(t12),nightSnow:register(t13);
Texture2D thinOvercast:register(t14),mediumOvercast:register(t15),thinNight:register(t16),mediumNight:register(t17);
Texture2D overcastClear:register(t18),winterCloud:register(t19),winterNight:register(t20),snowSky:register(t21);
Texture2D<float> sceneDepth:register(t22),sceneDepthB:register(t23);
// Final pass on the settings swap chain only. 1x1 control texel stores
// (bezel_r, bezel_g, bezel_b, corner_radius_px / 255) for hardware-antialiased rounded corners.
Texture2D controls:register(t24);
// Steady-state screen-resolution pre-composited background (10-bit RGB).
Texture2D cachedBg:register(t25);
Texture2D lunarMap:register(t26);
Texture2D springCloud:register(t27),springEvening:register(t28),autumnCloud:register(t29),autumnEvening:register(t30);
Texture2D weatherMask:register(t35),glassMask:register(t36);
float4 previewPS(float4 pos:SV_Position):SV_Target {
 float4 cfg=controls.Load(int3(0,0,0));
 float r=cfg.a*255.;
 float transition=saturate(-1.-frame)*.24;
 float corner=0.;
 if(r>.5){
  float2 hs=size*.5;
  float2 q=abs(pos.xy-hs)-(hs-r);
  float dist=length(max(q,0.))+min(max(q.x,q.y),0.)-r;
  corner=smoothstep(-.65,.65,dist);
 }
 float a=max(corner,transition);
 float3 col=lerp(float3(.95,.97,1.),cfg.rgb,saturate(corner/max(.001,a)));
 return float4(col,a);
}
SamplerState s;
float4 vs(uint id:SV_VertexID):SV_Position{return float4(id==2?3:-1,id==1?3:-1,0,1);}
float hash(float2 p){
 float3 a=frac(p.xyx*float3(.1031,.103,.0973));
 a+=dot(a,a.yzx+33.33);
 return frac((a.x+a.y)*a.z);
}
float weatherWeight(float2 uv){
 return hasWeatherMask>.5?weatherMask.SampleLevel(s,uv,0).r:1.;
}
float glassWeight(float2 uv){
 if(glassMaskMode<.5)return 1.;
 if(glassMaskMode>1.5)return 0.;
 if(hasGlassMask>.5)return glassMask.SampleLevel(s,uv,0).r;
 if(hasWeatherMask>.5)return weatherMask.SampleLevel(s,uv,0).r;
 return 1.;
}
float skyWeight(float2 uv){
 if(customCrop>.5 && !hasSky){
  float sy=customCrop>1.5?1.:min(1.,max(imageAspect,.1)/(size.x/size.y));
  float y=(uv.y-.5)/max(sy,.00001)+.5;
  float visible=customSky>.5?smoothstep(.62,.16,y):0.;
  return hasWeatherMask>.5?visible*weatherWeight(uv):visible;
 }
 float visible=0;
 if(hasSky){
  visible=sky.SampleLevel(s,uv,0).r;
  // Conservative intersection while the geometry transitions.
  [branch]if(hasSnowSky&&pack>0){
   float snowySky=snowSky.SampleLevel(s,uv,0).r;
   visible=pack>=(modernScene>.5?topSnow:1.)?snowySky:min(visible,snowySky);
  }
 }else if(legacy)visible=1-terrain.SampleLevel(s,uv,0).r;
 return hasWeatherMask>.5?visible*weatherWeight(uv):visible;
}

float digit(float2 p,float value){
 static const int bits[10]={31599,11415,29671,29647,23497,31183,31215,29257,31727,31695};
 int2 c=floor(p);
 if(any(c<0)||c.x>=3||c.y>=5)return 0;
 return (bits[(int)value%10]>>(14-c.x-3*c.y))&1;
}

float2 crop(float2 screen){
 if(customCrop>1.5)return screen;
 float imgAspect=customCrop>.5?max(imageAspect,.1):(16./9.);
 float aspect=size.x/size.y/imgAspect;
 float2 scale=min(1,float2(aspect,1/aspect));
 // Match Windows Fill: no overscan, centred horizontally, 1/3 top / 2/3 bottom vertically (centred for custom single images).
 float cy=customCrop>.5?.5:(1./3.);
 return float2(.5,cy)+(screen-float2(.5,cy))*scale;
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
  // Seasonal substrate is already eased by Simulation, including the first snowfall.
  float ww=saturate(season.w*(1-season.y)*(1-season.z));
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
 if(customCrop>.5&&customTint<=.5)return saturate(c*exposure);
 float twilight=saturate((glow+gold*.35)*(1-night)*(1-cloud));
 float3 lightTint=morning?float3(1.06,1.01,.93):float3(1.075,.99,.91);
 return saturate(lerp(c,c*lightTint,twilight*.65)*exposure);
}
float3 singleImageBackground(float2 uv){
 float3 c=summer.SampleLevel(s,uv,0).rgb;
 if(customTint<=.5)return saturate(c*exposure);
 float cloud=cloudAmount();
 float direct=(1-covered)*(1-smoothstep(0,1,cloud));
 float warmth=(glow*.22+gold*.15)*direct;
 float cold=blue*(1-.45*cloud);
 float brightness=lerp(1.-.12*cloud-wet*.06+warmth*.18,.58-.10*cloud-wet*.06,night)-.04*cold;
 c=saturate(c*brightness*lerp(1.,.92,covered));
 c=saturate(lerp(dot(c,float3(.213,.715,.072)),c,1.-.22*cloud-.14*night+warmth*.20));
 float3 nightTint=lerp(float3(1.,1.,1.),float3(.86,.91,1.04),night*.55);
 float3 warmTint=morning?float3(1.06,1.01,.94):float3(1.07,.99,.91);
 c*=lerp(nightTint,warmTint,saturate(warmth*2.2)*(1.-night));
 return saturate(c*exposure);
}
// Slot indices are resolved on the CPU. Static cases work on SM5 without
// relying on descriptor indexing, and avoid collisions with t22..t26.
float3 slotImage(int n,float2 uv){
 [branch]switch(n){
 case 0:return summer.SampleLevel(s,uv,0).rgb;
 case 1:return spring.SampleLevel(s,uv,0).rgb;
 case 2:return autumn.SampleLevel(s,uv,0).rgb;
 case 3:return winter.SampleLevel(s,uv,0).rgb;
 case 4:return white.SampleLevel(s,uv,0).rgb;
 case 5:return mist.SampleLevel(s,uv,0).rgb;
 case 6:return dark.SampleLevel(s,uv,0).rgb;
 case 10:return thinSnow.SampleLevel(s,uv,0).rgb;
 case 11:return mediumSnow.SampleLevel(s,uv,0).rgb;
 case 12:return overcastSnow.SampleLevel(s,uv,0).rgb;
 case 13:return nightSnow.SampleLevel(s,uv,0).rgb;
 case 14:return thinOvercast.SampleLevel(s,uv,0).rgb;
 case 15:return mediumOvercast.SampleLevel(s,uv,0).rgb;
 case 16:return thinNight.SampleLevel(s,uv,0).rgb;
 case 17:return mediumNight.SampleLevel(s,uv,0).rgb;
 case 18:return overcastClear.SampleLevel(s,uv,0).rgb;
 case 19:return winterCloud.SampleLevel(s,uv,0).rgb;
 case 20:return winterNight.SampleLevel(s,uv,0).rgb;
 case 22:return springCloud.SampleLevel(s,uv,0).rgb;
 case 23:return springEvening.SampleLevel(s,uv,0).rgb;
 case 24:return autumnCloud.SampleLevel(s,uv,0).rgb;
 case 25:return autumnEvening.SampleLevel(s,uv,0).rgb;
 default:return 0;
 }
}
float3 sceneCell(float4 slots,float2 uv,float cloud,float fogMix){
 int sun=(int)slots.x, cloudy=(int)slots.y, misty=(int)slots.z, evening=(int)slots.w;
 if(night>=.999 && evening!=255)return slotImage(evening,uv);
 float3 c=0;
 [branch]if(cloud>=.999 && cloudy!=255)c=slotImage(cloudy,uv);
 else{
  c=slotImage(sun,uv);
  [branch]if(cloud>.001){
   if(cloudy!=255)c=lerp(c,slotImage(cloudy,uv),cloud);
   else if(customTint>.5){
    float gray=dot(c,float3(.213,.715,.072));
    c=lerp(c,lerp(c,gray.xxx,.12)*(hasSky>.5?.86:.93),cloud);
   }
  }
 }
 [branch]if(fogMix>.001){
  if(misty!=255)c=lerp(c,slotImage(misty,uv),fogMix);
  else if(customTint>.5)c=lerp(c,lerp(dot(c,float3(.213,.715,.072)).xxx,c,.80)*.93+.04,fogMix*.55);
 }
 [branch]if(night>.001){
  if(evening!=255)c=lerp(c,slotImage(evening,uv),night);
  else if(customTint>.5){
   float3 n=lerp(dot(c,float3(.213,.715,.072)).xxx,c,.80)*float3(.49,.53,.60);
   c=lerp(c,n,night);
  }
 }
 return c;
}
float3 modernBackground(float2 uv){
 float cloud=authoredCloud(),f=kind==4?saturate(max(fog,mistAlpha)):0.;
 float3 c=0;
 [loop]for(int i=0;i<7;i++){
  float w=cellWeights[i/4][i%4];
  [branch]if(w>0.)c+=w*sceneCell(colorSlots[i],uv,cloud,f);
 }
 if(customTint>.5){
  float twilight=saturate((glow+gold*.35)*(1-night)*(1-cloud));
  c=lerp(c,c*(morning?float3(1.06,1.01,.93):float3(1.075,.99,.91)),twilight*.65);
 }
 return saturate(c*exposure);
}

float3 background(float2 screen){
#ifdef ATMOSPHERE_CACHED_BG
 return cachedBg.SampleLevel(s,screen,0).rgb;
#else
 float2 uv=crop(screen);
 float3 result=0;
 [branch]if(modernScene>.5)result=modernBackground(uv);
 else if(singleImage>.5)result=singleImageBackground(uv);
 else if(richSnow)result=richBackground(uv);
 else result=legacyBackground(uv,screen);
 return result;
#endif
}
float4 bgPS(float4 pos:SV_Position):SV_Target{
 return float4(background(pos.xy/size),1);
}
// The overcast snow variant is selected only at these exact endpoints.
// Keep authoredSnow's original interpolation, including between stages.
#ifdef ATMOSPHERE_SCALED_SNOW
#define ATMOSPHERE_SNOW_DAY 1
#endif
#ifdef ATMOSPHERE_SNOW_DAY
#define night 0.
#define covered 1.
#define cover 1.
#define flash 0.
#ifndef ATMOSPHERE_SCALED_SNOW
#define weatherSize float2(0,0)
#endif
#endif
static const float2x2 CLOUD_ROT=float2x2(.8,.6,-.6,.8);
float2 grad2(float2 p){
 float3 a=frac(p.xyx*float3(.1031,.1030,.0973));
 a+=dot(a,a.yzx+33.33);
 float2 g=frac((a.xx+a.yz)*a.zy)*2.-1.;
 return normalize(g+1e-5);
}
// Cache adjacent gradients in FP32. The fractional coordinates and
// interpolation stay per pixel, including the finest detail in moving clouds.
Texture2D<float2> gradients:register(t31);
float2 gradientPS(float4 pos:SV_Position):SV_Target{
 int2 pixel=int2(pos.xy);
 return grad2(float2(pixel)+latticeOffsets[pixel.y/128].xy);
}
// The first four Perlin functions are shared by the cloud deck and its five
// shadow rays. Tabulate in noise space, independent of screen size and time.
// Tile order and extents match CLOUD_TILES. The other octaves stay analytic.
Texture2D<float> cloudNoise:register(t34);
static const float2 tileStart[4]={float2(0,0),float2(1024,0),float2(2048,0),float2(0,1536)};
// With the 16:9 camera, |x| < 4.36 and 0 < z < 8.31 before the
// half-unit shadow offset. Include four cells of lattice snapping slack.
static const float2 tileCenter[4]={float2(0,4),float2(4,6),float2(15,4),float2(15,-11)};
float2 noiseOrigin(int b){
 return latticeOffsets[b].xy+float2(64,64+b*128)+tileCenter[b]-float4(10,16,24,48)[b];
}
float noiseRate(int b){return b==0?48.:32.;}
// C2-continuous 2D Perlin gradient noise in [0, 1].
float perlin2(float2 p,int band=-1){
 #if defined(ATMOSPHERE_SNOW_DAY) && !defined(ATMOSPHERE_SCALED_SNOW)
 if(band>=0&&band<4){
  int b=clamp(band,0,3);
  float2 texel=(p-noiseOrigin(b))*noiseRate(b)+tileStart[b];
  return cloudNoise.SampleLevel(s,texel/float2(3584,4608),0);
 }
#endif
 float2 i=floor(p),f=frac(p);
 float2 u=f*f*f*(f*(f*6.-15.)+10.);
 float2 g0,g1,g2,g3;
 int3 addr=int3(i-latticeOffsets[max(band,0)].xy,0);
 // A wide custom image or high octave can reach beyond its window.
 if(band<0||((band==4||band==5||band>=10)&&(uint)addr.x>=127)||
    (band>=10&&(uint)(addr.y-band*128)>=127)){
  g0=grad2(i);
  g1=grad2(i+float2(1,0));
  g2=grad2(i+float2(0,1));
  g3=grad2(i+float2(1,1));
 }else{
  g0=gradients.Load(addr);
  g1=gradients.Load(addr,int2(1,0));
  g2=gradients.Load(addr,int2(0,1));
  g3=gradients.Load(addr,int2(1,1));
 }
 float a=dot(g0,f);
 float b=dot(g1,f-float2(1,0));
 float c=dot(g2,f-float2(0,1));
 float d=dot(g3,f-float2(1,1));
 return lerp(lerp(a,b,u.x),lerp(c,d,u.x),u.y)*.7071+.5;
}
float cloudNoisePS(float4 pos:SV_Position):SV_Target{
 int b=pos.y>=1536?3:min(2,int(pos.x)/1024);
 return perlin2(noiseOrigin(b)+(pos.xy-tileStart[b])/noiseRate(b),b);
}
float shellHit(float dy,float r,float h){
 float b=r*dy;
 return sqrt(b*b+2.*r*h+h*h)-b;
}
// Fast 2-octave macro weather field for distant shadow taps.
float cloudMacro2(float2 p,float evolve){
 float n0=perlin2(p*.68+float2(1.7,5.2)+evolve*.06,0);
 float2 q1=mul(CLOUD_ROT,p*1.46)+float2(n0,-.6*n0)*.18;
 float n1=perlin2(q1+float2(8.3,2.9)-evolve*.05,1);
 return n0*.60+n1*.40;
}
// 4-octave mid-detail field for near/mid directional puff self-shadowing.
float cloudMid4(float2 p,float evolve){
 float n0=perlin2(p*.68+float2(1.7,5.2)+evolve*.06,0);
 float2 q1=mul(CLOUD_ROT,p*1.46)+float2(n0,-.6*n0)*.18;
 float n1=perlin2(q1+float2(8.3,2.9)-evolve*.05,1);
 float2 q2=mul(CLOUD_ROT,q1*2.08);
 float n2=perlin2(q2+float2(3.4,8.9)+evolve*.09,2);
 float2 q3=mul(CLOUD_ROT,q2*2.06);
 float n3=perlin2(q3+float2(9.2,2.1)-evolve*.11,3);
 return n0*.455+n1*.275+n2*.165+n3*.105;
}
// Full 7-octave Kolmogorov-spectrum Perlin cloud field (distance-filtered for zero shimmer).
// Pure smooth gradient noise with gentle macro drift yields real fluffy cumulus & wispy fringes.
float cloudField(float2 p,float lod,float evolve,float thresh){
 float n0=perlin2(p*.68+float2(1.7,5.2)+evolve*.06,0);
 float2 q1=mul(CLOUD_ROT,p*1.46)+float2(n0,-.6*n0)*.18;
 float n1=perlin2(q1+float2(8.3,2.9)-evolve*.05,1);
 float macro=n0*.60+n1*.40;
 // Early skip fine octaves in wide open clear sky.
 if(macro<thresh-.24)return macro*.85;
 float2 q2=mul(CLOUD_ROT,q1*2.08);
 float n2=perlin2(q2+float2(3.4,8.9)+evolve*.09,2);
 float2 q3=mul(CLOUD_ROT,q2*2.06);
 float n3=perlin2(q3+float2(9.2,2.1)-evolve*.11,3);
 float w0=.41,w1=.245,w2=.145,w3=.092;
 float w4=.056*lod,w5=.033*lod*lod,w6=.019*lod*lod;
 float sum=n0*w0+n1*w1+n2*w2+n3*w3;
 float norm=w0+w1+w2+w3;
 if(lod>.06){
  float2 q4=mul(CLOUD_ROT,q3*2.05);
  float n4=perlin2(q4+float2(5.6,11.4)+evolve*.15,10);
  sum+=n4*w4;norm+=w4;
  if(lod>.22){
   float2 q5=mul(CLOUD_ROT,q4*2.04);
   float n5=perlin2(q5+float2(1.9,6.7)-evolve*.18,11);
   sum+=n5*w5;norm+=w5;
   if(lod>.45){
    float2 q6=mul(CLOUD_ROT,q5*2.03);
    float n6=perlin2(q6+float2(7.3,4.1)+evolve*.22,12);
    sum+=n6*w6;norm+=w6;
   }
  }
 }
 return sum/norm;
}
// Delicate broken high-altitude cirrus wisps floating well above the cumulus deck.
float cirrusAlpha(float2 p,float cov,float overcast){
 float patch=smoothstep(.52,.80,perlin2(p*.30+float2(14.1,7.3),6));
 if(patch<=.001)return 0.;
 float2 dir=float2(.91,.41),perp=float2(-.41,.91);
 float2 cp=float2(dot(p,dir)*.28,dot(p,perp)*.82);
 float w1=perlin2(cp*.85+float2(5.1,2.3),7);
 float2 wp=cp*2.15+float2(w1*1.25,-w1*.75);
 float f=perlin2(wp,8);
 float fine=perlin2(mul(CLOUD_ROT,wp*2.2)+float2(w1*.6,f*.6),9);
 float streak=f*.58+fine*.42;
 float amount=smoothstep(.08,.36,cov)*(1.-overcast*.88);
 return smoothstep(.58,.87,streak)*patch*amount*.12;
}
float lightning(float2 screen){
 float2 d=(screen-flashCenter)*float2(size.x/size.y,1.);
 return .19+.81*exp(-dot(d,d)*3.6);
}
float overcastLevel(){return max(covered,smoothstep(.78,1.,cover));}
float cloudThreshold(){return lerp(.632,.350,pow(saturate(cover),1.55));}
float cloudOpacity(float density,float threshold){
 float o=overcastLevel();
 float d=saturate((density-threshold)/lerp(.175,.28,o));
 return 1.-exp(-pow(d,1.08)*lerp(4.6,3.0,o));
}
// Only procedural values are filtered. Background color, sky masks, depth,
// moon, lighting and particle composition always use the native pixel grid.
Texture2D<float4> weatherCloud:register(t32),weatherDetail:register(t33);
struct WeatherFields {float4 cloud:SV_Target0;float4 detail:SV_Target1;};
float fogStrands(float2 uv){
 float2 pos=float2(uv.x*(customCrop>.5?imageAspect:1.77778),uv.y);
 float2 windUV=float2(drift*.0019,drift*.00024);
 float low=perlin2(pos*float2(2.7,10.8)-windUV,4);
 float billows=perlin2(pos*float2(4.9,19.5)-windUV*1.45+float2(low,t*.027),5);
 return smoothstep(.27,.74,.54*low+.46*billows);
}
WeatherFields cloudSamples(float3 rd,float tBase,float tCirrus,float overcast,float thresh,float span){
 WeatherFields fields=(WeatherFields)0;
 float2 windDrift=float2(drift*.0018,drift*.00035);
 float evolve=drift*.00038;
 float2 p=rd.xz*tBase-windDrift;
 float lod=saturate(1.-(tBase-2.2)/5.0);
 // Calibrated on 7-octave Perlin distribution (mean ~0.50, std ~0.085):
 // cover=0.25 (少云) -> ~15% airy scattered fair-weather cumulus with vast open blue sky
 // cover=0.55 (多云) -> ~35% sculpted cumulus clouds with generous open blue sky breathing room
 // cover=1.00 (阴天) -> cohesive soft layered stratocumulus overcast deck
 float f=cloudField(p,lod,evolve,thresh);
 fields.cloud.x=f;
 if(cover>.08&&fog<.95)fields.detail.z=cirrusAlpha(rd.xz*tCirrus-windDrift*.42,cover,overcast);
 if((f-thresh)/span<=.002&&weatherSize.x<=0.)return fields;
 // 5-step continuous directional self-shadow march along sun direction on the cloud dome.
 // In cloud-plane coords, -z is UP on screen (smaller t), -x is LEFT on screen.
 // Match the warm side of the sky without a direction jump at noon.
 float2 sunDir2=normalize(float2((morning?-.62:.62)*sqrt(saturate(1.-noon))-.14*noon,lerp(-.45,-.84,saturate(noon*.85+.25))));
 float s0=cloudMid4(p+sunDir2*.022,evolve);
 float s1=cloudMid4(p+sunDir2*.060,evolve);
 float s2=cloudMid4(p+sunDir2*.135,evolve);
 float s3=cloudMacro2(p+sunDir2*.27,evolve);
 float s4=cloudMacro2(p+sunDir2*.50,evolve);
 fields.cloud.yzw=float3(s0,s1,s2);
 fields.detail.xy=float2(s3,s4);
 return fields;
}
WeatherFields weatherPS(float4 pos:SV_Position){
 float2 uv=crop(pos.xy/weatherSize);
 WeatherFields fields=(WeatherFields)0;
 // Mark skipped sky samples outside the valid density range. Bilinear
 // footprints straddling a roof or treetop are resolved at native resolution.
 fields.cloud.x=-60000.;
 [branch]if(cover>.01&&uv.y<.61&&skyWeight(uv)>0.){
  float2 ndc=float2((uv.x-.5)*(customCrop>.5?imageAspect:16./9.),.59-uv.y);
  float3 rd=normalize(float3(ndc.x,max(ndc.y,.012),1.45));
  float overcast=overcastLevel();
  fields=cloudSamples(rd,shellHit(rd.y,34.,1.),shellHit(rd.y,34.,2.5),overcast,cloudThreshold(),lerp(.175,.28,overcast));
 }
 if(allowFog>.5&&fog>.025)fields.detail.w=fogStrands(uv);
 return fields;
}
float3 renderClouds(float3 c,float3 skyBase,float2 screen,float2 uv){
 // Canonical 16:9 camera ray keeps cloud proportions 1:1 across 16:9, 21:9 and portrait.
 float2 ndc=float2((uv.x-.5)*(customCrop>.5?imageAspect:16./9.),.59-uv.y);
 float horizonFade=smoothstep(-.01,.055,ndc.y);
 if(horizonFade<=.001)return c;
 float3 rd=normalize(float3(ndc.x,max(ndc.y,.012),1.45));
 float overcast=overcastLevel();
 float fogDamp=smoothstep(.35,.95,fog);
 float covIn=smoothstep(.01,.10,cover);
 float daylight=1.-night;
 float twi=saturate((glow*1.10+gold*.72)*daylight*(1.-overcast*.80));
 float3 warmSun=morning>.5?float3(1.10,.86,.74):float3(1.14,.78,.52);
 float3 ambNight=skyBase*.86+float3(.018,.026,.044);
 float moonRim=0.;
 if(night>.01&&fraction>.01){
  float2 md=(screen-moon)*float2(size.x/size.y,1.);
  moonRim=exp(-length(md)*4.2)*night*fraction*(1.-overcast*.7);
 }
 // 1. Delicate high-altitude cirrus veil behind the cumulus deck.
 float tCirrus=shellHit(rd.y,34.,2.5);
 float tBase=shellHit(rd.y,34.,1.0);
 float thresh=cloudThreshold();
 float span=lerp(.175,.28,overcast);
 WeatherFields fields=(WeatherFields)0;
 fields.cloud.x=-1.;
 [branch]if(weatherSize.x>0.){
  fields.cloud=weatherCloud.SampleLevel(s,screen,0);
  fields.detail=weatherDetail.SampleLevel(s,screen,0);
 }
 [branch]if(fields.cloud.x<0.)fields=cloudSamples(rd,tBase,tCirrus,overcast,thresh,span);
 float ca=fields.detail.z*horizonFade*covIn*(1.-fogDamp);
 if(ca>.001){
  float3 cirrusCol=lerp(lerp(float3(.96,.98,1.),warmSun*.96,twi*.84),ambNight+float3(.16,.22,.32)*moonRim,night);
  float aerialC=saturate((1.-exp(-max(0.,tCirrus-5.0)*.10))*.68);
  cirrusCol=lerp(cirrusCol,skyBase,aerialC);
  c=lerp(c,saturate(cirrusCol*exposure),ca);
 }
 // 2. Primary continuous 7-octave cumulus deck on curved atmosphere dome.
 // Zero UV-folding, zero raymarch pancake slicing, full Kolmogorov cloud edge detail.
 float f=fields.cloud.x;
 float dens=saturate((f-thresh)/span);
 if(dens<=.002)return c;
 // Physical Beer-Lambert optical opacity: feathery translucent fringes, dense opaque cores.
 float cloudAlpha=cloudOpacity(f,thresh);
 float s0=fields.cloud.y,s1=fields.cloud.z,s2=fields.cloud.w;
 float s3=fields.detail.x,s4=fields.detail.y;
 float d0=saturate((s0-thresh)/span);
 float d1=saturate((s1-thresh)/span);
 float d2=saturate((s2-thresh)/span);
 float d3=saturate((s3-thresh+.01)/(span*1.1));
 float d4=saturate((s4-thresh+.02)/(span*1.2));
 // Crisp local cauliflower puff slope toward sun + multi-scale self-shadow extinction.
 float puffSlope=saturate(.5+(f-s0)*7.2);
 float puffDome=saturate(.5+(f-s1)*4.0);
 float od=d0*.18+d1*.28+d2*.34+d3*.32+d4*.26;
 // Overcast deck: cohesive soft silver-grey tonal depth seamlessly matched to authored sky.
 float overShade=saturate(.44+(puffSlope-.5)*.32+(puffDome-.5)*.34+(1.-od*.58)*.42);
 float3 overCloud=skyBase*lerp(.80,1.07,overShade);
 float3 cloudCol=overCloud;
 [branch]if(overcast<1.||night>0.){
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
  cloudCol=lerp(dayCloud,overCloud,overcast);
  // Night clouds: soft dark indigo silhouettes with subtle cool silver rim near moon.
  float nightShade=saturate(.38+.36*lit+.26*puffDome);
  float3 nightCloud=ambNight*lerp(.82,1.16,nightShade)+float3(.20,.28,.42)*moonRim*(.40+.60*lit);
  cloudCol=lerp(cloudCol,nightCloud,night);
 }
 // Thunderstorm lightning illuminates storm cloud undersides from within.
 if(flash>.004){
  cloudCol+=float3(.80,.90,1.)*flash*lightning(screen)*(.24+.56*dens)*overcast;
 }
 // Soft photographic highlight rolloff above 0.94.
 float3 overKnee=max(0.,cloudCol-.94);
 cloudCol=cloudCol-overKnee+overKnee/(1.+overKnee*2.6);
 // Aerial perspective smoothly blends distant horizon clouds into the scene's own sky.
 float aerial=saturate((1.-exp(-max(0.,tBase-2.6)*lerp(.12,.18,overcast)))*.74);
 cloudCol=lerp(cloudCol*exposure,skyBase,aerial);
 float opacityCap=lerp(.96,.64,overcast)*lerp(1.,.82,night);
 // Retain the sky's photographic contrast cap, but let dense clouds
 // extinguish the lunar disc behind them instead of leaving a ghost image.
 float extinction=cloudAlpha*horizonFade*covIn*(1.-fogDamp*.75);
 if(fraction>.0001)c=lerp(c,skyBase,saturate(extinction*(1.-opacityCap)/max(.01,1.-extinction*opacityCap)));
 return lerp(c,saturate(cloudCol),extinction*opacityCap);
}
float lunarRadius(){return max(9,min(viewport.x,viewport.y)*.021);}
float2 lunarOffset(float2 screen){return (screen-moon)*viewport/lunarRadius();}
float3 moonlight(float3 c,float2 screen){
 float2 b=lunarOffset(screen);
 float r=lunarRadius(),m=length(b),disk=saturate(.5+(1.-m)*r);
 float elevation=smoothstep(.05,.39,moon.y);
 float3 tintMoon=lerp(float3(.90,.953,1.),float3(1.,.873,.705),elevation*elevation);
 float a=smoothstep(.61,.995,night)*(1.-smoothstep(.62,1.,cover))*(1.-.75*fog);
 float outer=exp(-m/(2.4+3.5*damp))*(.053+.074*damp);
 float inner=exp(-max(0.,m-1.)*1.68)*.157;
 c+=a*fraction*tintMoon*(inner+outer);
 [branch]if(disk>0.){
  float z=sqrt(saturate(1.-dot(b,b)));
  // Longitude zero is the near side. Keep geography independent of the terminator.
  float2 st=float2(.5+atan2(b.x,max(.0001,z))*.15915494,.5+asin(clamp(b.y,-1.,1.))*.31830989);
  float lod=max(0.,log2(81.49/r));
  float albedo=lunarMap.SampleLevel(s,st,lod).r;
  float sunZ=2.*fraction-1.;
  float sunX=sqrt(saturate(1.-sunZ*sunZ));
  float mu=dot(b,float2(cos(rotation),sin(rotation)))*sunX+z*sunZ;
  float penumbra=.043+.58/r;
  float day=smoothstep(-penumbra,penumbra,mu);
  float reflectance=lerp(.69,1.05,sqrt(saturate(2.*max(0.,mu)/max(.035,mu+z))));
  float3 lit=tintMoon*(.265+.96*albedo)*reflectance;
  float3 earthshine=float3(.064,.092,.139)*(.56+albedo)*(1.-.62*fraction);
  // Atmospheric light and the halo remain visible over the unlit side.
  c=lerp(c,lerp(max(c,earthshine),lit,day),a*disk);
 }
 return c;
}
// Attenuate only the few pixels covered by a star or a meteor, using the same
// dome projection, drift, density and cirrus as the main sky pass.
float skyTransmission(float2 screen,float2 uv){
 float a=skyWeight(uv);
 if(fraction>.0001){
  float d=length(lunarOffset(screen));
  a*=smoothstep(1.,1.+1./lunarRadius(),d)*(1.-.86*fraction*exp(-d*.32));
 }
 if(cover<=.01||a<=0.)return a;
 float2 ndc=float2((uv.x-.5)*(customCrop>.5?imageAspect:16./9.),.59-uv.y);
 float3 rd=normalize(float3(ndc.x,max(ndc.y,.012),1.45));
 float dist=shellHit(rd.y,34.,1.);
 float2 flow=float2(drift*.0018,drift*.00035);
 float threshold=cloudThreshold();
 float density=cloudField(rd.xz*dist-flow,saturate(1.-(dist-2.2)/5.),drift*.00038,threshold);
 float horizon=smoothstep(-.01,.055,ndc.y)*smoothstep(.01,.10,cover);
 float fogDamp=smoothstep(.35,.95,fog);
 float cirrus=cirrusAlpha(rd.xz*shellHit(rd.y,34.,2.5)-flow*.42,cover,overcastLevel())*horizon*(1.-fogDamp);
 return a*(1.-cirrus)*(1.-cloudOpacity(density,threshold)*horizon*(1.-fogDamp*.75))*(1.-fog);
}
float3 air(float3 c,float2 screen){
 bool showMoon=night>.61&&fraction>.0001;
 [branch]if(cover<=.01&&!showMoon)return c;
 float2 uv=crop(screen);
 // Below the cloud horizon, refracted terrain needs no sky-mask lookup.
 [branch]if(!showMoon&&uv.y>=.60)return c;
 float visible=skyWeight(uv);
 float3 base=c;
 [branch]if(visible>0){
  [branch]if(showMoon)c=moonlight(c,screen);
  [branch]if(cover>.01)c=renderClouds(c,base,screen,uv);
 }
 return lerp(base,c,visible);
}
float3 atmosphere(float3 c,float2 screen,float direct){
 bool singleNoTint=customCrop>.5&&customTint<=.5;
 if(singleNoTint&&customSky<=.5&&!hasSky&&modernScene<=.5&&flash<=.001)return c;
 float warm=(glow+gold*.38)*direct;
 float twilight=saturate(warm+blue*(1.-covered));
 bool shadows=allowCloudShadows>.5&&!singleNoTint&&cover>.01&&direct>.015&&night<.99;
 bool fogOn=allowFog>.5&&!singleNoTint&&fog>.025;
 bool needsDistance=shadows||fogOn||flash>.001;
 [branch]if(twilight<=.001&&!needsDistance)return c;
 float2 uv=crop(screen);
 float outdoor=weatherWeight(uv);
 float sky=skyWeight(uv);
 float side=(morning?-.36:.36)*sqrt(saturate(1.-noon));
 float2 sun=float2(.5+side,.47-noon*.62);
 float2 ds=(uv-sun)*float2(customCrop>.5?imageAspect:1.77778,1.);
 [branch]if(twilight>.001&&(!singleNoTint||sky>.001)){
  float h2=(uv.y-.49)*(uv.y-.49);
  float low=exp(-sqrt(h2+.00045)*4.6);
  float front=exp(-dot(ds,ds)*2.8);
  float3 hue=morning?float3(1.,.664,.383):float3(1.,.492,.26);
  float horizon=exp(-h2*146.);
  float nearSun=exp(-dot(ds,ds)*23.);
  float scatter=low*(.095+.47*front)+horizon*.19*front;
  c=lerp(c,hue,saturate(warm*scatter)*lerp(singleNoTint?0.:.13*outdoor,1.,sky));
  c+=warm*nearSun*sky*float3(.29,.153,.061);
  c=lerp(c,float3(.12,.24,.46),(.17*blue+.07*warm*(1.-front))*sky*(1.-covered));
  if(!singleNoTint)c*=1.+float3(.139,.013,-.115)*warm*(.36+.64*front)*(1.-sky)*outdoor;
 }
 [branch]if(!needsDistance)return c;
 float dist=1.-smoothstep(.33,1.,uv.y);
 [branch]if(hasDepth&&sky<.999){
  float da=hasDepthA?sceneDepth.SampleLevel(s,uv,0):1.;
  float db=hasDepthB?sceneDepthB.SampleLevel(s,uv,0):1.;
  float2 z=depthNear*exp2(float2(da,db)*depthLog);
  float2 farMix=1.-exp(-z*.036);
  if(da>=.9999)farMix.x=dist;
  if(db>=.9999)farMix.y=dist;
  dist=lerp(farMix.x,farMix.y,depthMix);
 }
 [branch]if(shadows&&sky<.999){
  // Low-frequency projection of the same wind-driven cloud deck onto visible terrain.
  float2 p=float2((uv.x-.5)*4.4-side*.85,2.35+2.8*dist+.55*(.6-uv.y));
  p-=float2(drift*.0018,drift*.00035);
  float cloud=cloudMacro2(p,drift*.00038);
  float shade=smoothstep(cloudThreshold()-.04,cloudThreshold()+.125,cloud);
  c*=1.-float3(.19,.16,.12)*shade*direct*(1.-night)*(1.-sky)*smoothstep(.01,.30,cover)*(1.-.43*dist)*outdoor;
 }
 [branch]if(fogOn){
  float valley=exp(-abs(uv.y-.525)*10.);
  float strands;
  [branch]if(weatherSize.x>0.)strands=weatherDetail.SampleLevel(s,screen,0).w;
  else strands=fogStrands(uv);
  float optical=fog*((.14+.55*valley)*strands+.32*dist)*outdoor;
  optical*=lerp(1.,.19,sky)*(kind==4?.79:.41);
  float3 haze=lerp(float3(.76,.83,.90),float3(.10,.17,.255),night);
  haze+=float3(.13,.045,-.028)*warm;
  c=lerp(c,haze,1.-exp(-optical));
 }
 [branch]if(flash>.001)c+=float3(.59,.71,.92)*flash*lightning(screen)*(.32+.54*sky+.21*dist)*lerp(.10,1.,outdoor);
 return c;
}
float3 rainbowLight(float3 c,float2 screen,float sunFactor){
 float aspect=size.x/size.y;
 float2 center=float2(lerp(.50,morning?.68:.32,smoothstep(.8,1.55,aspect)),.61+.10*noon);
 float radius=(.42-.035*noon)*min(size.y,size.x*1.35);
 float2 delta=(screen-center)*size;
 float width=.042*min(size.x,size.y);
 float d=length(delta);
 float u=(d-radius)/width+.5;
 // Evaluate the spectrum only across the visible band.
 [branch]if(u<-.4||u>1.5||delta.y>=0.)return c;
 float arc=smoothstep(0.,.82,-delta.y/radius)*skyWeight(crop(screen));
 float3 spectrum=(u-float3(.79,.54,.245))*float3(4.2,4.6,4.3);
 spectrum=exp(-spectrum*spectrum);
 float band=max(spectrum.x,max(spectrum.y,spectrum.z));
 return lerp(c,float3(1.,.90,1.)*spectrum+.12,rainbow*sunFactor*arc*.20*band);
}
float4 ps(float4 pos:SV_Position):SV_Target{
 float2 screen=pos.xy/size;
 float2 p=(screen-.5)*float2(size.x/size.y,1);
#ifdef ATMOSPHERE_SNOW_DAY
 // Snow at or above the first stage has no bare-season contribution.
 float3 base=saturate(authoredSnow(float3(0,0,0),crop(screen),1.)*exposure);
#else
 float3 base=background(screen);
#endif
 float3 c=air(base,screen);
 float direct=(1-covered)*(1-smoothstep(0,1,cloudAmount()));
 float sunFactor=direct*(1-night)*(.64+.36*noon);
 c=atmosphere(c,screen,direct);
 [branch]if(rainbow>.08&&sunFactor>.01)c=rainbowLight(c,screen,sunFactor);
 if(frame>=0){
 float2 q=(screen-float2(.44,.46))*100;
 if(all(q>=-1)&&q.x<25&&q.y<6){
 float v=floor(frame/pow(10,5-clamp(floor(q.x/4),0,5)));
 c=.04+.94*digit(float2(q.x-4*floor(q.x/4),q.y),v);
 }
 if(length(p-float2(.36*sin(t),.16))<.032)c=float3(1,.38,.09);
 }
 return float4(c*cutBrightness,1);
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
float4 spriteColor(Vertex v){
 float2 q=v.q;
 float tile=v.meta.y,a=v.meta.z,k=v.meta.w,r=length(q);
 float2 screen=v.pos.xy/size;
 [branch]if(hasWeatherMask>.5 && tile<0 && tile>-12.5 && tile!=-6 && tile!=-11){
  a*=weatherWeight(crop(screen));
  clip(a-.00001);
 }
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
 bool rain=kind>=5&&kind<=8;
 float glass=rain ? 1 : saturate(residue*1.6);
 float opacity=normal.a*a*glass*glassOpacity*glassWeight(crop(screen));
 clip(opacity-.00001);
 float2 n=normal.rg*2-1;
 float sn=sin(v.meta.x),cs=cos(v.meta.x);
 float2 rn=float2(n.x*cs-n.y*sn,n.x*sn+n.y*cs);
 // Use logical size so changing render scale cannot turn a wet mark into a bead.
 float bead=tile>=12.||kind==13 ? 1. : (rain?smoothstep(8.,11.,v.dim.x):0.);
 float2 refracted=clamp(screen-rn*float2(size.y/size.x,1)*k*lerp(.06,1.,bead),.002,.998);
 float3 col=background(refracted);
 [branch]if(diameter>5.)col=air(col,refracted);
 float3 film=col*(.87+.08*rn.y)+.015;
 [branch]if(bead==0.)return float4(film,opacity);
 float rim=smoothstep(.5,.98,length(rn));
 float bottom=smoothstep(.12,.95,rn.y),top=smoothstep(.12,.95,-rn.y);
 col*=1+bottom*.20-top*.18;
 col+=float3(.84,.92,1)*bottom*rim*.21-float3(.04,.08,.14)*top*rim*.06;
 // A narrow reflection breaks up on subpixel beads. Widen only the small glints.
 float focus=smoothstep(4,15,diameter);
 float spec=pow(saturate(dot(normalize(float3(rn,max(.05,normal.b*2-1))),normalize(float3(-.34,-.52,.78)))),lerp(12,42,focus));
 col+=float3(.95,.98,1)*spec*lerp(.40,.62,focus);
 [branch]if(flash>0.)col+=float3(.82,.90,1)*flash*lightning(screen)*(.25+rim*.55);
 // Only sliding drops use tiles 12-15. Shade the soft edge, never the clear center.
 if(tile>=12.)col*=1.-.75*normal.a*(1.-normal.a);
 // Straight alpha. Fade the layer once, preserving refraction at the rim.
 return float4(lerp(film,col,bead),opacity);
 }
 // Desktop-edge sprites are already in viewport space. Interpolate the two
 // adjacent snow heights so adjoining strips meet even at reduced scale.
 if(tile==-13){
 float h=lerp(a,k,q.x*.5+.5);
 float y=(1-q.y)*v.dim.y*.5;
 float alpha=saturate(.5+(h-y)*size.y/viewport.y)*saturate(h*1.4);
 float3 snow=lerp(float3(.64,.76,.88),float3(.995,1,1),smoothstep(0,.92,y/max(h,.01)));
 snow*=.96+.07*hash(floor(v.pos.xy));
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
 float tips=max(1-abs(x)*(2.1+k),max(.38+.48*k-abs(x+.43)*2.,.78-.37*k-abs(x-.48)*2.6));
 tips+=.085*sin((x+k)*19.);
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
 float progress=q.y*.5+.5;
 float width=k*lerp(.37,1.,smoothstep(.05,.88,progress));
 float aa=min(width,saturate(.5+(width-abs(q.x)*v.dim.x)*.5));
 float taper=smoothstep(.01,.32,progress)*(1.-smoothstep(.93,1.,progress));
 float energy=(.20+.84*progress)*taper;
 float luma=dot(background(screen),float3(.21,.72,.07));
 float contrast=lerp(.56,.86,luma)*(1.-night*.22);
 float3 color=lerp(float3(.66,.76,.86),float3(.94,.975,1.),progress);
 return float4(color,a*aa*energy*contrast);
 }
 if(tile==-2||tile==-3){
  float near=smoothstep(4.,15.,v.dim.x);
  float angle=atan2(q.y,q.x);
  float wobble=sin(k*29.+t*(.7+k));
  float fold=1.+near*(.12*sin(angle*3.+k*23.)+.09*cos(angle*5.+k*15.)+.24*wobble*q.y*q.y);
  float d=length(float2(q.x*(1.+.24*near),q.y))*fold;
  float focused=exp(-d*d*3.5)*1.07;
  float soft=exp(-r*r*4.9)*.51;
  float alpha=tile==-3?lerp(focused*.78,soft,.65+.3*wobble):focused;
  float sheen=.95+.05*wobble;
  return float4(float3(.94,.969,1.)*sheen,a*alpha*(1.-smoothstep(.75,1.,r))*(kind==13?.76:1.));
 }
 if(tile==-5){
  float width=max(.035,1.4/v.dim.y);
  float wave=exp(-abs(r-.81)/width)-.54*exp(-abs(r-.66)/width)+.45*exp(-abs(r-.39)/width);
  float2 offset=q*wave*float2(size.y/size.x,1.)*.0017;
  float3 reflection=background(saturate(screen+offset));
  float light=wave*(.34-.14*q.y);
  return float4(saturate(reflection+light),a*(1.-smoothstep(.85,1.,r))*1.55);
 }
 if(tile==-6||tile==-11){
  a*=skyTransmission(screen,crop(screen));
  if(tile==-6){
   float3 tintStar=lerp(float3(1.,.82,.65),float3(.68,.82,1.),smoothstep(.12,.86,k));
   float psf=exp(-r*r*12.)+.11*exp(-r*r*3.);
   return float4(tintStar,a*psf*(1.-smoothstep(.8,1.,r)));
  }
  float u=.5+.5*q.x;
  float trail=u*u*exp(-q.y*q.y*14.);
  float2 delta=float2((1.-u)*v.dim.x-1.3,q.y*2.5);
  float head=exp(-dot(delta,delta)*.45);
  return float4(lerp(float3(.60,.76,1.),float3(1.,.98,.90),head),a*(.63*trail*(1.-k)+head));
 }
 if(tile==-7){
  float core=exp(-dot(q,q)*min(50.,.23*v.dim.x*v.dim.x));
  float halo=exp(-r*3.9)*smoothstep(.12,.78,a);
  float3 fly=lerp(float3(.58,.94,.22),float3(1.,.99,.65),saturate(core*2.4));
  return float4(fly,a*saturate(core+.59*halo)*(1.-smoothstep(.7,1.,r)));
 }
 if(tile==-8){
  float side=morning?.19:.81;
  float light=.45+.55*exp(-abs(screen.x-side)*2.);
  return float4(float3(1.,.947,.78),a*light*exp(-r*r*4.));
 }
 static const float3 palette[7]={float3(255,224,234),float3(255,238,243),float3(252,206,222),float3(222,154,66),float3(204,102,48),float3(182,68,48),float3(176,130,72)};
 float face=frac(k)*2.-1.;
 k=floor(k);
 float3 paint=palette[(int)k]/255;
 float2 folded=q;
 folded.y+=.12*(1.-q.x*q.x)*face+.043*sin(5.*q.x+k);
 float2 u=float2(folded.x,abs(folded.y));
 bool petal=tile==-9;
 // Fade detail by rendered pixels, independent of viewport scale.
 float pixels=v.dim.x*size.x/viewport.x;
 float detail=smoothstep(6.,12.,pixels);
 float shape=0;
 if(!petal&&(k==3||k==5)){
 // Irregular serrated maple lobes with a curved midrib.
 [branch]if(detail>0.)u.y+=detail*(.024*sin(43.*u.x+q.y*k)+.014*sin(24.*q.y));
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
 float foldLight=saturate(.52+.38*face+.21*folded.y+.12*sin(v.meta.x*2.));
 [branch]if(detail>0.){
  float3 basePaint=paint;
  float vein=saturate(.9-u.y*v.dim.y*.48)*saturate(2.-2.*u.x);
  if(!petal){
   float fleck=perlin2(folded*5.1+k);
   float rib=abs(frac((u.x-u.y*.65)*4.+k*.17)-.5);
   float secondary=(1.-smoothstep(.0,.09,rib))*smoothstep(10.,25.,pixels);
   paint*=.85+.24*fleck;
   paint=lerp(paint,float3(.30,.155,.047),.39*vein+.22*secondary);
   paint=lerp(paint,float3(.79,.44,.105),.21*smoothstep(.53,.8,fleck));
   shape=max(shape,detail*saturate(.58-u.y*v.dim.y*.38)*step(u.x,-.68));
  }else{
   paint+=float3(.02,.05,.041)*vein;
   paint*=.96+.04*cos(11.*u.y+u.x*3.);
  }
  paint=lerp(basePaint,paint,detail);
 }
 paint*=lerp(float3(.73,.70,.73),float3(1.07,1.03,.96),foldLight)*(1.-.48*night);
 return float4(paint,a*shape);
}

float4 spritePS(Vertex v):SV_Target{float4 c=spriteColor(v);c.rgb*=cutBrightness;return c;}
