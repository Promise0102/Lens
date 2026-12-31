// Adapted for Lens from BrimDeck.Core/MusicLayout.cs and BrimDeck's
// MusicLyrics presentation. Apache-2.0, see licenses/BrimDeck-SOURCES.md.
// This file is included inside IslandWindow::Impl. All dimensions are DIP.
    SeekHandler seekHandler;
    static constexpr int MusicLike=5,MusicRepeat=6,MusicSeek=7,MusicSettings=8;
    float scrubFraction=0;
    ULONGLONG scrubUntil=0;
    bool ShowScrub()const {
        return (pressed==MusicSeek||GetTickCount64()<scrubUntil)&&MusicEnabled(MusicSeek);
    }
    std::wstring MusicApp() const {
        const auto& app=view.media.app;
        if(app=="LumaDesk:preview")return view.english?L"Preview":L"预览";
        if(app.empty())return L"Lens";
        auto name=player_icon::Identity(app);
        if(name==L"cloudmusic.exe")return view.english?L"NetEase Music":L"网易云音乐";
        if(name==L"qqmusic.exe")return view.english?L"QQ Music":L"QQ 音乐";
        if(name==L"spotify.exe")return L"Spotify";
        if(name==L"kugou.exe")return L"酷狗音乐";
        if(name==L"kwmusic.exe")return L"酷我音乐";
        if(name==L"msedge.exe")return L"Edge";
        if(name.size()>4)return name.substr(0,name.size()-4);
        return view.english?L"Media":L"媒体播放";
    }
    void MusicHeader(float w,float alpha) {
        if(w<265)return;
        auto& c=*canvas;
        if(w>=400)c.Text(view.time.substr(0,5),{w/2-35,4,70,20},11,0xb1b2bc,.9f*alpha,
            WidgetTextWeight::Medium,WidgetTextAlign::Center);
        if(HasMedia()){
            const auto label=MusicApp();
            const auto space=std::min(136.f,w-(w>=400?w/2+46.f:161.f)-42.f);
            if(space>26){
                const auto fit=FitWeightedText(c,label,space,11,WidgetTextWeight::Medium);
                c.Text(fit,{w-42-space,4,space,20},11,0xcbcbd4,.86f*alpha,WidgetTextWeight::Medium,WidgetTextAlign::Right);
            }
        }
        SettingsGear(w,alpha);
    }
    void SettingsGear(float w,float alpha){
        auto& c=*canvas;
        const float x=w-23,y=14,a=alpha*(hoverHit==MusicSettings?1.f:.64f);
        c.AnnularSector(x,y,4.5f,5.9f,0,360,0xe1e1ec,a);
        c.AnnularSector(x,y,1.45f,2.7f,0,360,0xe1e1ec,a);
        for(int i=0;i<8;++i){
            const float angle=.78539816f*static_cast<float>(i),dx=std::sin(angle),dy=std::cos(angle);
            c.Line(x+dx*5.4f,y+dy*5.4f,x+dx*7.f,y+dy*7.f,0xe1e1ec,a,1.7f);
        }
    }
    bool MusicEnabled(int id) const {
        const auto& m=view.media;
        if(!m.available||m.app=="LumaDesk:preview")return false;
        if(id==MusicLike)return m.liked==0||m.liked==1;
        if(id==MusicRepeat)return m.canRepeat&&m.repeatMode>=0&&m.repeatMode<=2;
        if(id==MusicSeek)return m.duration>0&&m.positionKnown&&m.canSeek&&seekHandler&&
            (!m.estimatedPosition||(m.app=="LumaDesk:caption"&&!m.neteaseSongId.empty()));
        if(id<1||id>3)return false;
        if(m.canPrevious||m.canToggle||m.canNext)return id==1?m.canPrevious:id==2?m.canToggle:m.canNext;
        return m.app.empty()||m.canControl;
    }
    static float MusicX(float w,int id){
        const int slot=id==MusicRepeat?-2:id==MusicLike?2:id-2;
        return w*(.5f+.174f*static_cast<float>(slot));
    }
    int MusicHit(float x,float y,float w)const{
        if(y<30&&x>w-40)return MusicSettings;
        if(y>=155&&y<182&&x>=12&&x<=w-12)return MusicEnabled(MusicSeek)?MusicSeek:299;
        if(y>=183&&y<229){
            for(int id:{MusicRepeat,1,2,3,MusicLike})
                if(std::abs(x-MusicX(w,id))<std::min(w*.085f,26.f))return MusicEnabled(id)?id:299;
            return 299;
        }
        return 0;
    }
    void Scrub(LPARAM l){
        const auto x=static_cast<float>(GET_X_LPARAM(l))*96.f/static_cast<float>(CanvasDpi());
        scrubFraction=std::clamp((x-viewSlide-18)/std::max(1.f,width.x-36),0.f,1.f);
        if(!animating)Place();
    }
    void MusicSideControl(int id,float x,float y,float alpha){
        if(!MusicEnabled(id))return;
        auto& c=*canvas;
        if(hoverHit==id)c.Rounded({x-18,y-18,36,36},18,0xffffff,alpha*.13f);
        if(id==MusicRepeat){
            const bool active=view.media.repeatMode!=0;
            const auto color=active?accent:0x9e9ea6u;
            for(float sign:{1.f,-1.f}){
                const float u=x+sign*4,v=y+sign*4;
                c.Line(x-sign*5,v,u,v,color,alpha,1.6f);
                c.Line(x-sign*5,v,x-sign*7,y+sign*2,color,alpha,1.6f);
                c.Line(x-sign*7,y+sign*2,x-sign*7,y-sign,color,alpha,1.6f);
                c.Line(u-sign*2.5f,v-2.5f,u,v,color,alpha,1.6f);
                c.Line(u-sign*2.5f,v+2.5f,u,v,color,alpha,1.6f);
            }
            if(view.media.repeatMode==1)c.Text(L"1",{x+4,y-12,9,11},9,color,alpha,true);
            return;
        }
        const auto color=view.media.liked?0xff4858u:0xd5d5ddu;
        // Two lobes, a rounded base and a single point.
        const std::vector<float> heart{x,y+6.7f,x-6,y+.8f,x-7,y-2,x-6.5f,y-4.6f,x-4.3f,y-6,
            x-1.9f,y-5.8f,x,y-4.1f,x+1.9f,y-5.8f,x+4.3f,y-6,x+6.5f,y-4.6f,x+7,y-2,x+6,y+.8f};
        if(view.media.liked)c.Polygon(heart,color,alpha,.9f);
        else for(std::size_t j=0;j<heart.size();j+=2)
            c.Line(heart[j],heart[j+1],heart[(j+2)%heart.size()],heart[(j+3)%heart.size()],color,alpha,1.55f);
    }
    void MusicLines(float left,float span,float alpha,bool narrow){
        const auto& m=view.media;
        const auto current=ShowLyric();
        const auto lines=m.lyrics?m.lyrics:m.untimedPreview;
        const bool waiting=!m.positionKnown&&m.untimedPreview;
        const float regular=narrow?11.f:12.5f,focus=CaptionSize();
        const auto label=[&](const std::wstring& str,float center,float size,float length,float opacity){
            const auto fit=FitWeightedText(*canvas,str,length,size,WidgetTextWeight::Medium);
            canvas->Text(fit,{left,center-10,length,20},size,0xc2c2cb,opacity*alpha,WidgetTextWeight::Medium);
        };
        if(!canvas->PushClip({left,37,span,113}))return;
        if(current&&(!lines||liveLine)){
            Lyric({left,82,span,26},focus,accent,alpha);
            if(!lyricNext.empty())label(lyricNext,120,regular,span,.72f);
        }else if(waiting&&lines&&!lines->empty()){
            label(view.english?L"Waiting for timing":L"等待播放进度",51,regular,std::max(10.f,span-31),.95f);
            const auto count=std::min<std::size_t>(3,lines->size());
            for(std::size_t i=0;i<count;++i)
                label((*lines)[i].text,81.f+static_cast<float>(i)*22.f,regular,span,.75f-.09f*static_cast<float>(i));
        }else if(lines&&!lines->empty()){
            const auto& rows=*lines;
            int index=-1;
            if(current){
                const auto it=std::upper_bound(rows.begin(),rows.end(),lyricStart,
                    [](double pos,const auto& row){return pos<row.start;});
                index=static_cast<int>(it-rows.begin())-1;
            }else if(!waiting){
                const auto it=std::lower_bound(rows.begin(),rows.end(),lyricNow,
                    [](const auto& row,double pos){return row.start<pos;});
                index=static_cast<int>(it-rows.begin())-1;
                if(it==rows.end())index=static_cast<int>(rows.size());
            }
            const float t=Rolling()?std::clamp(static_cast<float>(GetTickCount64()-lyricChanged)/RollDuration(),0.f,1.f):1.f;
            const float shift=1-LyricSpring(t);
            for(int n=-3;n<=2;++n){
                const auto pos=index+n;
                if(pos<0||pos>=static_cast<int>(rows.size()))continue;
                const float delta=static_cast<float>(n)+shift;
                const float center=94+delta*22;
                const float length=std::max(10.f,span-(center<65?31.f:0.f));
                const float edge=std::clamp(3.f-std::abs(delta),0.f,1.f);
                if(edge<=.005f)continue;
                if(!n&&current){
                    CueLine(lyricText,{left,center-12,length,24},focus,accent,alpha*(.73f+.27f*Smooth(t)),lyricProgress,true);
                }else if(n||!current){
                    label(rows[static_cast<std::size_t>(pos)].text,center,regular,length,edge*(std::abs(delta)>1.55f?.61f:.79f));
                }
            }
        }else if(m.localLyricsMissing){
            label(view.english?L"No local lyrics":L"未找到本地歌词",81,regular,span,.95f);
            label(view.english?L"Enable online lyrics in Settings":L"可在设置中开启在线歌词",105,regular,span,.72f);
        }else{
            label(view.english?L"Lyrics unavailable":L"暂无可用歌词",94,regular,span,.78f);
        }
        canvas->PopClip();
    }
    void DrawMusicPage(float w,float alpha){
        if(alpha<=.01f||w<240)return;
        using W=WidgetTextWeight;
        using A=WidgetTextAlign;
        auto& c=*canvas;
        if(!HasMedia()){
            c.Text(view.english?L"Nothing playing":L"暂无播放内容",{18,89,w-36,28},18,0xffffff,.95f*alpha,W::Semibold,A::Center);
            c.Text(view.english?L"Play music to see controls and lyrics":L"播放音乐后显示控制与歌词",{18,122,w-36,20},12,0xb5b5bd,.88f*alpha,W::Normal,A::Center);
            return;
        }
        const bool narrow=w<420;
        const auto& m=view.media;
        const float side=18,info=std::clamp((w-2*side)*.36f,88.f,200.f),gap=narrow?10.f:20.f;
        const float cx=side+info/2,divider=side+info+gap,left=divider+gap;
        const float art=narrow?58.f:64.f,sz=narrow?16.f:19.f;
        const WidgetRect picture{cx-art/2,69-art/2,art,art};
        if(cover)c.ImageBitmap(cover,picture,alpha,art*.17f);
        else if(playerIcon.Image())c.ImageBitmap(playerIcon.Image(),picture,alpha,art*.17f);
        else PlayerBadge(picture,alpha);
        const auto title=m.title.empty()?MusicApp():m.title;
        c.Text(FitWeightedText(c,title,info,sz,W::Bold),{side,107,info,25},sz,0xf9f9fb,alpha,W::Bold,A::Center);
        const auto artist=m.artist.empty()?MusicApp():m.artist;
        if(artist!=title)c.Text(FitWeightedText(c,artist,info,narrow?12.f:13.5f,W::Medium),
             {side,132,info,20},narrow?12.f:13.5f,0xafafb8,.93f*alpha,W::Medium,A::Center);
        c.Line(divider,46,divider,141,0xffffff,.12f*alpha,1);
        MusicLines(left,w-side-left,alpha,narrow);
        Bars(w-side-24,58,17,5,2.5f,2.8f,alpha);
        const bool known=m.positionKnown||(m.app.empty()&&m.duration>0);
        const bool dragging=ShowScrub();
        const bool hot=dragging||hoverHit==MusicSeek;
        const double elapsed=dragging?m.duration*scrubFraction:std::max(0.,Position());
        const float fraction=known&&m.duration>0?static_cast<float>(std::clamp(elapsed/m.duration,0.,1.)):0;
        const float bar=hot?6.f:3.6f,extent=w-2*side,filled=fraction*extent;
        c.Rounded({side,164-bar/2,extent,bar},bar/2,0xffffff,.2f*alpha);
        if(filled>0)c.Rounded({side,164-bar/2,std::max(filled,bar),bar},bar/2,accent,alpha);
        if(hot)c.Ellipse({side+filled-4.5f,159.5f,9,9},0xffffff,alpha);
        const std::wstring time=known?(m.estimatedPosition?L"≈":L"")+Duration(static_cast<unsigned>(elapsed)):L"–:––";
        c.Text(time,{side,169,76,16},10.5f,0xababba,.95f*alpha,W::Medium);
        c.Text(m.duration>0?Duration(static_cast<unsigned>(m.duration)):L"–:––",{w-side-76,169,76,16},
               10.5f,0xababba,.95f*alpha,W::Medium,A::Right);
        for(int id:{1,2,3})Control(id,MusicX(w,id),205,alpha*(MusicEnabled(id)?1.f:.34f));
        for(int id:{MusicRepeat,MusicLike})MusicSideControl(id,MusicX(w,id),205,alpha);
    }
