cbuffer Frame {
 float2 size;float t,exposure;
 float4 season;
 float night,cover,fog,pack;
 float rain,snow,wind,wet;
 float2 sun,moon;
 float phase,storm,frame,effect;
}
Texture2D summer,spring,autumn,winter,white,mist,dark,terrain;
SamplerState s;
float4 vs(uint id:SV_VertexID):SV_Position{return float4(id==2?3:-1,id==1?3:-1,0,1);}
float hash(float2 p){
 float3 a=frac(p.xyx*float3(.1031,.103,.0973));
 a+=dot(a,a.yzx+33.33);
 return frac((a.x+a.y)*a.z);
}
float ridge(float x){
 static const float2 pts[28]={
 float2(0,199),float2(40,194),float2(83,201),float2(125,193),float2(150,191),float2(179,185),float2(206,184),
 float2(234,189),float2(258,184),float2(280,182),float2(306,187),float2(351,201),float2(380,199),float2(411,206),
 float2(430,205),float2(453,212),float2(488,203),float2(518,208),float2(544,206),float2(578,209),float2(608,213),
 float2(638,211),float2(674,214),float2(702,212),float2(726,214),float2(751,203),float2(777,201),float2(800,204)};
 float y=199;
 [unroll]for(int i=1;i<28;i++)y+=(pts[i].y-pts[i-1].y)*saturate((800*x-pts[i-1].x)/(pts[i].x-pts[i-1].x));
 return y/450;
}
float particles(float2 p,float depth,float amount,bool streak){
 p.x-=p.y*wind;
 p-=float2(streak?0:.025*sin(t*.91+depth*19+p.y*4),t*(streak?1.65:.105)*depth);
 p*=float2(streak?54:26,streak?10:26)/depth;
 float2 id=floor(p);
 float n=hash(id);
 float2 d=frac(p)-.105-.79*float2(hash(id+31),hash(id-8));
 float r=length(d*float2(1,streak?.28:1));
 return step(n,amount)*(1-smoothstep(.014,.045+hash(id+14)*.044,r));
}
float digit(float2 p,float value){
 static const int bits[10]={31599,11415,29671,29647,23497,31183,31215,29257,31727,31695};
 int2 c=floor(p);
 if(any(c<0)||c.x>=3||c.y>=5)return 0;
 return (bits[(int)value%10]>>(14-c.x-3*c.y))&1;
}
float4 ps(float4 pos:SV_Position):SV_Target{
 float2 screen=pos.xy/size;
 float2 p=(screen-.5)*float2(size.x/size.y,1);
 float2 uv=.5+p*float2(.5625,1)*min(1,1.777778*size.y/size.x);
 float rim=0;
 float shore=smoothstep(.45,.68,uv.y)*(1-smoothstep(.70,.78,uv.y));
 uv.x+=shore*.00024*sin(uv.x*68+t*1.4)*sin(uv.y*47+t*1.8);
 float lake=smoothstep(.76,.87,uv.y);
 uv.y+=lake*.0005*sin(uv.y*470+t*1.3+uv.x*26);
 [branch]if(wet>.001){
 float2 g=p*24;
 float n=hash(floor(g));
 float2 d=frac(g)-.5+.28*sin(n*float2(152,224)+float2(0,t*.32));
 d.y*=.79;
 float len=length(d);
 float radius=.03+.14*hash(floor(g)+11);
 float drop=step(n,wet*.54)*(1-smoothstep(radius-.015,radius,len));
 uv+=drop*d*.054;
 rim=drop*(smoothstep(.5,1,len/radius)*(-d.y*4-.23)+.63*exp(-1800*dot(d+.04,d+.04)));
 }
 float3 c=summer.Sample(s,uv).rgb*season.x+spring.Sample(s,uv).rgb*season.y+autumn.Sample(s,uv).rgb*season.z+winter.Sample(s,uv).rgb*season.w;
 float3 mask=terrain.Sample(s,uv).rgb;
 float altitude=ridge(uv.x)-uv.y;
 float sky=smoothstep(0,.006,altitude);
 float coat=step(.001,mask.r)*saturate(pack+(mask.b-.5)*pack*(1-pack)*.5);
 coat=lerp(coat,smoothstep(mask.g-.03,mask.g+.03,pack)*step(.001,mask.r),4*pack*(1-pack)*.55);
 float3 ice=white.Sample(s,uv).rgb;
 c=lerp(c,ice,coat);
 float bank=.04*sin(t*.09+uv.x*11+uv.y*24);
 float clouds=.065*sin(uv.x*9+t*.035+sin(uv.y*16))+.035*cos(uv.y*37+uv.x*11+t*.07);
 c=lerp(c,mist.Sample(s,uv).rgb,saturate(cover*(1+sky*clouds)+fog*(.56+bank)));
 if(effect==11||effect==18||effect==19){
 float edge=smoothstep(.24,.53,max(abs(screen.x-.5),abs(screen.y-.5)));
 float crystal=hash(floor(uv*float2(1200,680)));
 float frost=edge*(.13+.32*crystal)*(.5+.5*cos(240*uv.y+13*sin(57*uv.x)));
 c=lerp(c,float3(.87,.94,1),frost*(effect==19?.43:1));
 }
 float3 dusk=float3(1,.54,.27)*saturate(1-abs(sun.y-.43)*8);
 c=c*(1-.27*cover)+dusk*(.09+.23*sky);
 c=lerp(c,lerp(dark.Sample(s,uv).rgb,ice*float3(.29,.38,.53),coat*smoothstep(0,.07,-altitude)),night);
 float2 a=(uv-sun)*float2(1.77778,1),b=(uv-moon)*float2(1.77778,1);
 float r=length(a),m=length(b);
 float lit=smoothstep(-.04,.04,b.x/.019*sin(phase*6.283)-sqrt(saturate(1-m*m/.000361))*cos(phase*6.283));
 float3 glow=float3(1,.86,.62)*(.33*exp(-9*r)+1-smoothstep(.018,.019,r))*(1-night);
 glow+=night*(lit*(1-smoothstep(.018,.019,m))+.14*exp(-24*m));
 float2 stars=uv*float2(190,107);
 glow+=night*step(.985,hash(floor(stars)))*(1-smoothstep(.01,.1,length(frac(stars)-.5)))*(.48+.21*sin(t*2+uv.x*443));
 c+=sky*glow*saturate(1-cover*1.8-fog);
 c+=storm*.26*pow(saturate(cos(t*.79)),250)*(.6+.4*cos(t*45));
 if(effect==9)c+=sky*.19*exp(-abs(length(p-float2(0,.5))-.76)*80)*(.5+.5*cos((length(p-float2(0,.5))-.76)*173+float3(0,2,4)));
 [branch]if(rain>0)c+=.22*(particles(p,.75,rain,true)+particles(p,1.2,rain,true));
 [branch]if(snow>0){
 float flakes=.4*particles(p,.55,snow,false)+.68*particles(p,.89,snow,false)+.86*particles(p,1.48,snow,false);
 c=lerp(c,.98,saturate(flakes));
 }
 if(effect==4||effect==14)c=lerp(c,effect==4?float3(1,.76,.78):float3(.95,.46,.12),particles(p,1.8,.19,false));
 if(effect==10)c+=float3(.85,1,.32)*particles(p+float2(.02*sin(t),.12*t),1.3,.06,false)*(.5+.5*sin(t*2+uv.x*67))*(1-sky);
 c=c*exposure+rim;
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
