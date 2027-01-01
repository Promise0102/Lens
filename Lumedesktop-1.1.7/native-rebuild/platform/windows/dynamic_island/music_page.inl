// Adapted for Lens from BrimDeck.Core/MusicLayout.cs and BrimDeck's
// MusicLyrics presentation. Apache-2.0, see licenses/BrimDeck-SOURCES.md.
// This file is included inside IslandWindow::Impl. All dimensions are DIP.
    SeekHandler seekHandler;
    static constexpr int MusicLike=5,MusicRepeat=6,MusicSeek=7,MusicSettings=8;
    float scrubFraction=0;
    ULONGLONG scrubUntil=0;
    bool ShowScrub()const {
        return island_window::lens_island_scrubbing(pressed==MusicSeek,scrubUntil,GetTickCount64(),MusicEnabled(MusicSeek));
    }
    std::wstring MusicApp() const {
        const auto& app=view.media.app;
        const auto name=player_icon::Identity(app);
        std::wstring result;
        island_window::lens_island_app_label(island_window::Borrow(app),island_window::View(name),view.english,
            &result,[](void* ctx,island_window::Text value)noexcept{static_cast<std::wstring*>(ctx)->assign(value.ptr,value.size);});
        return result;
    }
    island_paint::Controls MusicControls() const {
        const auto& m=view.media;
        return {m.liked,m.repeatMode,m.available,m.app=="LumaDesk:preview",m.app.empty(),m.canControl,
            m.canPrevious,m.canToggle,m.canNext,m.canRepeat,m.canSeek,static_cast<bool>(seekHandler),
            m.positionKnown,m.duration>0,m.estimatedPosition,m.app=="LumaDesk:caption"&&!m.neteaseSongId.empty()};
    }
    bool MusicEnabled(int id) const {
        return island_paint::lens_island_music_enabled(MusicControls(),id);
    }
    int MusicHit(float x,float y,float w) const {
        return island_paint::lens_island_music_hit(MusicControls(),x,y,w);
    }
    void Scrub(LPARAM l){
        const auto x=static_cast<float>(GET_X_LPARAM(l))*96.f/static_cast<float>(CanvasDpi());
        scrubFraction=island_paint::lens_island_scrub(x,viewSlide,width.x);
        if(!clock.Running())Place();
    }
    void MusicHeader(float w,float alpha,bool gearOnly=false) {
        const auto name=HasMedia()&&!gearOnly?MusicApp():std::wstring{};
        island_paint::lens_island_music_header(island_paint::Paint(*canvas),island_paint::View(view.time),
            island_paint::View(name),w,alpha,highlight(MusicSettings),gearOnly);
    }
    void SettingsGear(float w,float alpha){MusicHeader(w,alpha,true);}
    island_paint::Music MusicState(const std::wstring& app) const {
        const auto& m=view.media;
        island_paint::Music result{island_paint::View(app),dynamic_island::ffi::Borrow(m.lyrics?m.lyrics:m.untimedPreview),
            MusicControls(),{},highlight(FocusMusicHit),ShowScrub(),!m.positionKnown&&m.untimedPreview,
            m.localLyricsMissing,dynamic_island::CaptionOnly(m)};
        for(int id=1;id<=MusicSettings;++id)result.hot[id]=highlight(id);
        return result;
    }
    void DrawMusicCard(WidgetRect card,float alpha) {
        const std::wstring app;
        const auto state=MusicState(app);
        const auto media=PaintMedia();
        ShowLyric();
        const auto captions=PaintLyrics();
        const auto result=island_paint::lens_island_music_card(island_paint::Paint(*canvas),&media,&state,&captions,card,alpha);
        CommitInk(result.ink);
        for(unsigned i=0;i<result.count;++i){
            const auto& hit=result.hits[i];
            workspaceHits.push_back({hit.area,hit.id});
        }
    }
    void DrawMusicPage(float w,float alpha) {
        if(alpha<=.01f||w<240)return;
        const auto name=MusicApp();
        const auto state=MusicState(name);
        const auto media=PaintMedia(state.dragging);
        ShowLyric();
        const auto captions=PaintLyrics();
        CommitInk(island_paint::lens_island_music_page(island_paint::Paint(*canvas),&media,&state,&captions,w,alpha));
    }
