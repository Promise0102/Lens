// Rebuild the two transparent, static optical backgrounds with
// @resvg/resvg-js 2.6.2. All controls and connection states are native UI.
const {Resvg} = require("@resvg/resvg-js");
const fs = require("node:fs");
const path = require("node:path");
const output = path.join(__dirname, "../app/src/main/res/drawable-nodpi");
fs.mkdirSync(output,{recursive:true});

function optic(dark) {
  const c = "#ffffff";
  const color = dark?"#b5daff":"#536377";
  const prism = ["#cf6cff","#8d5cff","#5f82ff","#42c9ff","#37edcf","#ffea5d","#ffac49","#ff7462"];
  const stops = arr => arr.map(([n,k,a])=>'<stop offset="'+n+'" stop-color="'+k+'" stop-opacity="'+a+'"/>').join("");
  const radial = (id,arr)=>'<radialGradient id="'+id+'">'+stops(arr)+'</radialGradient>';
  const linear = (id,x2,y2,arr)=>'<linearGradient id="'+id+'" x2="'+x2+'" y2="'+y2+'">'+stops(arr)+'</linearGradient>';
  let out = '<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="648" viewBox="0 0 400 216"><defs>';
  const base = dark?"#5474ac":"#91aacb";
  out += radial("haze",[[0,base,.42],[.6,base,.11],[1,base,0]]);
  out += radial("spot",[[0,c,.99],[.1,"#d9eaff",.95],[.26,"#8abdff",.56],[.58,"#4e8eff",.19],[1,"#4e8eff",0]]);
  out += radial("warm",[[0,"#fff7d0",1],[.12,"#ffdfaa",.8],[.55,"#ffad70",.22],[1,"#ffc47b",0]]);
  out += radial("iris",dark?[[0,"#183461",.32],[.58,"#0a101d",.52],[.80,"#304771",.37],[.91,"#668acc",.26],[.965,"#07254d",.74],[1,"#99bfea",.72]]:[[0,c,.19],[.6,c,.12],[.82,"#b4c6e1",.17],[.92,c,.5],[.985,"#b6c2d1",.72],[1,c,.96]]);
  out += linear("silver",.81,1,[[0,"#72bfff",1],[.13,c,1],[.24,"#9ec6fb",.85],[.38,"#697b91",.93],[.52,"#d6deeb",.9],[.67,"#9b7f66",.97],[.81,c,1],[.9,"#9cc3fc",.97],[1,"#dde5fe",.9]]);
  for(let i=0;i<8;i++){
    const hue=prism[i];
    out+=linear("p"+i,1,0,[[0,c,.0],[.12,dark?"#bedaff":c,.26],[.51,dark?"#adc8ff":"#9bb7d4",.30],[.82,hue,.52],[1,hue,.17]]);
    out+=radial("h"+i,[[0,hue,.35],[1,hue,0]]);
  }
  out += linear("veil",1,0,[[0,c,0],[.07,c,1],[.93,c,1],[1,c,0]]);
  out += linear("vveil",0,1,[[0,c,0],[.05,c,1],[.94,c,1],[1,c,0]]);
  out+='<mask id="mx"><rect width="400" height="216" fill="url(#veil)"/></mask>';
  out+='<mask id="my"><rect width="400" height="216" fill="url(#vveil)"/></mask>';
  out+='</defs><g mask="url(#mx)"><g mask="url(#my)">';
  function ellipse(x,y,rx,ry,id,opacity=1,angle=0) {
    out+='<ellipse cx="'+x+'" cy="'+y+'" rx="'+rx+'" ry="'+ry+'" fill="url(#'+id+')" opacity="'+opacity+'" transform="rotate('+angle+' '+x+' '+y+')"/>';
  }
  function stroke(d,h,w,o){
    out+='<path d="'+d+'" stroke="'+h+'" stroke-width="'+w+'" opacity="'+o+'" fill="none" stroke-linecap="round"/>';
  }
  const coords=(deg,r)=>[200+r*Math.cos(deg*Math.PI/180),108+r*Math.sin(deg*Math.PI/180)].map(n=>n.toFixed(3)).join(' ');
  const arc=(r,a,b,h,w,o)=>stroke("M"+coords(a,r)+" A"+r+" "+r+" 0 0 1 "+coords(b,r),h,w,o);
  ellipse(200,108,198,108,'haze',dark?.7:.65);
  ellipse(145,177,127,15,'spot',.28,-24);
  ellipse(254,176,118,14,'warm',.28,24);
  ellipse(120,108,172,32,'spot',dark?.29:.49);
  for(let i=0;i<8;i++){
    const j=i-3.5;
    ellipse(326,108+j*5.5,117,7.6,"h"+i,dark?.71:.56,j*4.2);
    stroke("M-8 "+(108+12.5*j)+" L104 "+(108+4.6*j)+" L198 "+(108+.54*j)+" L296 "+(108+1.45*j)+" L408 "+(108+11.1*j),"url(#p"+i+")",1,.9);
    stroke("M-2 "+(108+12.5*j)+" L104 "+(108+4.6*j),dark?"#daeaff":"#ffffff",.63,.62);
    stroke("M296 "+(108+1.45*j)+" L409 "+(108+11.1*j),prism[i],.65,dark?.81:.49);
  }
  out+='<circle cx="200" cy="108" r="95.5" fill="url(#iris)" stroke="url(#silver)" stroke-width="1.35"/>';
  for(let k=0;k<16;k++){
    arc(65+k*1.72,186+Math.sin(k)*3,302+Math.cos(k)*4,color,.35,(dark?.035:.024)+k*.006);
    arc(65+k*1.72,-8+Math.sin(k)*2,121+Math.cos(k)*4,color,.38,(dark?.05:.02)+k*.007);
  }
  for(const a of [0,180]){
    arc(96.8,a+2,a+176,"url(#silver)",.75,.65);
    arc(95.6,a+9,a+126,c,.88,.92);
    arc(93.9,a+7,a+121,dark?"#111628":"#aca8b0",1.55,.8);
    arc(91.6,a+5,a+113,"url(#silver)",1.3,.91);
    arc(90.5,a+15,a+66,dark?"#498dff":"#d3a666",.9,.86);
    arc(89.3,a+32,a+103,"#ffac5b",.61,.7);
    arc(86.6,a+34,a+109,c,.52,.4);
    arc(93,a+111,a+165,"#e1ccaa",.77,.84);
    arc(95.4,a+47,a+87,"#fafaff",1.06,.98);
    arc(94.8,a+130,a+167,"#77c2ff",.6,.96);
    for(let j=0;j<3;j++)arc(92.3-j*.82,a+119+j*4,a+146-j*3,prism[j+1],.46,.9);
  }
  for (const angle of [228,48,145,325]){
    const strong=angle===228 || angle===48;
    const [x,y]=coords(angle,93).split(" ").map(Number);
    ellipse(x,y,strong?39:25,13,strong?"spot":"warm",dark?.94:.85,angle+90);
    ellipse(x,y,15,2.5,strong?"spot":"warm",1,angle+90);
    arc(93,angle-6,angle+6,c,strong?1.35:.78,.99);
  }
  for(const a of [0,90,180,270]){
    stroke('M'+coords(a,83)+' L'+coords(a,92.3),dark?"#eef5ff":"#344257",1.05,.96);
    for (let k=-3;k<=3;k++) if(k!==0){
      const theta=a+k*2.1;
      stroke('M'+coords(theta,87)+' L'+coords(theta,89.7),color,.48,.58);
    }
  }
  ellipse(200,108,40,11,"spot",dark?.7:.55);
  ellipse(297,108,26,8,"warm",.84);
  ellipse(103,108,17,7,"spot",.64);
  out+="</g></g></svg>";
  return out;
}
for(const dark of [false,true]){
  const image=new Resvg(optic(dark)).render();
  fs.writeFileSync(path.join(output, dark?"lens_optic_dark.png":"lens_optic_light.png"),image.asPng());
}
