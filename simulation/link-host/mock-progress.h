struct DesktopSource {
    std::vector<Target> Scan(const std::function<bool()>&){
        Target t;
        t.app="fixture.exe";t.runtime={7,15};t.reading={2.0,102.0,53.0};
        Target browser=t;browser.app="msedge.exe";
        Target chat=t;chat.app="ChatGPT.exe";
        Target secret=t;secret.app="1password.exe";
        Target finished=t;finished.reading.value=102.0;
        Target stale=t;stale.reading.low=stale.reading.high;
        Target bad=t;bad.app="D:\\Desktop\\File.exe";
        if(fixture::progress==-6)return {browser,chat,secret,finished,stale,bad};
        return {browser,chat,secret,finished,stale,bad,t};
    }
    std::optional<Target> Sample(const Target& source){
        ++fixture::ticks;
        auto t=source;
        switch(fixture::progress.load()){
            case -1:return {};
            case -2:t.runtime={8,16};t.reading.value=102;break;
            case -3:t.reading.high=53;break;
            case -4:t.created.dwLowDateTime=100;t.reading.value=102;break;
            case -5:t.reading.value=std::numeric_limits<double>::quiet_NaN();break;
            case -7:t.reading.value=103;break;
            default:t.reading.value=2.0+fixture::progress.load()/10.;
        }
        return t;
    }
};
