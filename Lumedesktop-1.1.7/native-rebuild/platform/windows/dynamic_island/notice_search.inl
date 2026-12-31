// Included in IslandWindow::Impl. The layered island does not take keyboard
// focus. Only an explicit search opens this owned, IME-capable edit control.
    static constexpr UINT EndSearchMessage=WM_APP+0x6f0;
    bool DividerHit(int hit) const {
        if(page!=IslandPage::History||hit<HistoryRowHit)return false;
        const auto i=static_cast<std::size_t>(hit-HistoryRowHit);
        return i<inbox.actions.size()&&inbox.actions[i].kind==notice_columns::Kind::Split;
    }
    void EndHistorySearch(bool clear){
        const auto old=noticeSearch;noticeSearch=nullptr;
        if(old)DestroyWindow(old);
        if(noticeSearchFont)DeleteObject(noticeSearchFont);
        noticeSearchFont=nullptr;inbox.searching=false;
        if(clear)inbox.Search({});
    }
    static LRESULT CALLBACK SearchProcedure(HWND control,UINT msg,WPARAM w,LPARAM l,UINT_PTR tag,DWORD_PTR data){
        auto self=reinterpret_cast<Impl*>(data);
        if(msg==WM_NCDESTROY)RemoveWindowSubclass(control,SearchProcedure,tag);
        if(tag==1&&msg==WM_CTLCOLOREDIT){
            auto dc=reinterpret_cast<HDC>(w);
            SetTextColor(dc,RGB(245,245,245));
            SetBkColor(dc,RGB(31,31,31));SetDCBrushColor(dc,RGB(31,31,31));
            return reinterpret_cast<LRESULT>(GetStockObject(DC_BRUSH));
        }
        if(self->noticeSearch){
            if(tag==1&&msg==WM_COMMAND&&HIWORD(w)==EN_CHANGE){
                wchar_t text[121]{};
                GetWindowTextW(reinterpret_cast<HWND>(l),text,121);
                self->inbox.Search(text);
                if(!self->animating)self->Place();
                return 0;
            }
            if(tag==2&&(msg==WM_KILLFOCUS||(msg==WM_KEYDOWN&&(w==VK_ESCAPE||w==VK_RETURN)))){
                PostMessageW(self->hwnd,EndSearchMessage,msg==WM_KEYDOWN&&w==VK_ESCAPE,reinterpret_cast<LPARAM>(self->noticeSearch));
                if(msg==WM_KEYDOWN)return 0;
            }
        }
        return DefSubclassProc(control,msg,w,l);
    }
    void BeginHistorySearch(){
        if(!hwnd||noticeSearch)return;
        const auto box=inbox.field;
        POINT at{Px(box.x),Px(box.y)};
        if(!ClientToScreen(hwnd,&at))return;
        noticeSearch=CreateWindowExW(WS_EX_TOOLWINDOW,L"STATIC",L"",WS_POPUP,at.x,at.y,
            Px(box.width),Px(box.height),hwnd,nullptr,instance,nullptr);
        if(!noticeSearch)return;
        const auto edit=CreateWindowExW(0,L"EDIT",inbox.query.c_str(),WS_CHILD|WS_VISIBLE|ES_AUTOHSCROLL,
            0,0,Px(box.width),Px(box.height),noticeSearch,nullptr,instance,nullptr);
        const auto data=reinterpret_cast<DWORD_PTR>(this);
        if(!edit||!SetWindowSubclass(noticeSearch,SearchProcedure,1,data)||!SetWindowSubclass(edit,SearchProcedure,2,data)){
            EndHistorySearch(false);return;
        }
        noticeSearchFont=CreateFontW(-Px(13),0,0,0,FW_NORMAL,FALSE,FALSE,FALSE,DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,CLIP_DEFAULT_PRECIS,CLEARTYPE_QUALITY,DEFAULT_PITCH,L"Microsoft YaHei UI");
        SendMessageW(edit,WM_SETFONT,reinterpret_cast<WPARAM>(noticeSearchFont),TRUE);
        SendMessageW(edit,EM_SETLIMITTEXT,120,0);
        inbox.searching=true;hoverExpanded=false;KillTimer(hwnd,CollapseTimer);
        Place();ShowWindow(noticeSearch,SW_SHOW);
        SetForegroundWindow(noticeSearch);SetFocus(edit);
        SendMessageW(edit,EM_SETSEL,0,-1);
    }
    void HistoryMenu(){
        POINT at{};GetCursorPos(&at);
        const auto chosen=inbox.selected;
        const auto entry=HistoryEntry(chosen);
        const std::vector<LumeWidgetMenu::Action> actions{
            {view.english?L"Mark all as read":L"全部标为已读",1,true},
            {view.english?L"Copy conversation":L"复制会话正文",2,entry&&notice_columns::HasText(*entry)},
            {view.english?L"Reset columns":L"恢复分栏宽度",3,true}};
        menuOpen=inbox.menu=true;KillTimer(hwnd,CollapseTimer);
        const auto command=LumeWidgetMenu::ShowItems(hwnd,at,actions,true);
        menuOpen=inbox.menu=false;
        if(!history||page!=IslandPage::History)return;
        if(command==1){
            inbox.Choose(notice_columns::Kind::ReadAll,*history);SyncReadMarkers();
        }else if(command==2){
            IslandClip clip;
            for(const auto& group:inbox.Groups(*history))if(group.Contains(chosen)){
                for(auto it=group.items.rbegin();it!=group.items.rend();++it)if(notice_columns::HasText(**it)){
                    if(!clip.text.empty())clip.text+=L"\r\n";
                    clip.text+=(*it)->body;
                }
            }
            if(!clip.text.empty())CopyEntry(clip);
        }else if(command==3){
            inbox.share=notice_columns::Columns::DefaultShare;inbox.folded=false;
        }
        Place();
    }
