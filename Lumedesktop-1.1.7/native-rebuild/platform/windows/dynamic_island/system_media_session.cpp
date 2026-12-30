#include "platform/windows/dynamic_island/system_media_session.h"
#include "platform/windows/dynamic_island/external_media_playback_intent.h"
#include "platform/windows/dynamic_island/media_timeline.h"
#include "platform/windows/text_util.h"
#include <windows.h>
#include <winrt/base.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Foundation.Collections.h>
#include <winrt/Windows.Media.Control.h>
#include <winrt/Windows.Media.h>
#include <winrt/Windows.Storage.Streams.h>
#include <wincrypt.h>
#include <algorithm>
#include <chrono>
#include <condition_variable>
#include <cstdint>
#include <deque>
#include <mutex>
#include <string>
#include <thread>
#include <utility>
#include <vector>

namespace lume::platform::windows {
namespace {
using namespace winrt::Windows::Media::Control;
using Session=GlobalSystemMediaTransportControlsSession;
using Sessions=GlobalSystemMediaTransportControlsSessionManager;
using Status=GlobalSystemMediaTransportControlsSessionPlaybackStatus;
using Properties=GlobalSystemMediaTransportControlsSessionMediaProperties;
using Command=system_media::Command;
using Caps=system_media::Capabilities;
using Kind=system_media::Kind;
using Type=winrt::Windows::Media::MediaPlaybackType;
using RepeatMode=winrt::Windows::Media::MediaPlaybackAutoRepeatMode;
template <class Operation>
auto Await(const Operation& op, int milliseconds=350) {
    using Async=winrt::Windows::Foundation::AsyncStatus;
    const auto state=op.wait_for(std::chrono::milliseconds(milliseconds));
    if(state==Async::Started){op.Cancel();throw winrt::hresult_error(HRESULT_FROM_WIN32(ERROR_TIMEOUT));}
    return op.GetResults();
}
std::wstring Safe(winrt::hstring value) { return value.c_str() ? std::wstring(value.c_str()) : std::wstring{}; }
bool NeteaseSource(std::wstring app) {
    if (app.empty() || app.size() > 512) return false;
    const auto slash = app.find_last_of(L"\\/");
    if (slash != app.npos) app.erase(0, slash + 1);
    for (auto& c : app) if (c >= L'A' && c <= L'Z') c = static_cast<wchar_t>(c - L'A' + L'a');
    // AppUserModelID can be an executable, a dotted ID or a packaged app ID.
    const auto word = [](wchar_t c) { return (c >= L'a' && c <= L'z') || (c >= L'0' && c <= L'9'); };
    for (const std::wstring_view marker : {L"cloudmusic", L"neteasecloudmusic", L"网易云音乐"}) {
        const auto at = app.find(marker);
        if (at == app.npos) continue;
        const auto end = at + marker.size();
        if ((!at || !word(app[at - 1])) && (end == app.size() || !word(app[end]))) return true;
    }
    return false;
}
struct NeteaseReading {
    dynamic_island::Media media;
    ULONGLONG at = 0;
    double rate = 1;
};
std::optional<NeteaseReading> ReadNetease(const GlobalSystemMediaTransportControlsSessionManager& manager) {
    if (!manager) return {};
    std::optional<NeteaseReading> paused;
    for (const auto& candidate : manager.GetSessions()) {
        try {
            const auto app = Safe(candidate.SourceAppUserModelId());
            if (!NeteaseSource(app)||system_media::DouyinApp(system_media::Fold(app))) continue;
            const auto playback = candidate.GetPlaybackInfo();
            const auto status = playback.PlaybackStatus();
            if (status != Status::Playing && (status != Status::Paused || paused)) continue;
            // Lyrics are optional. A hung metadata provider must not occupy
            // the media control worker indefinitely.
            const auto metadata = candidate.TryGetMediaPropertiesAsync();
            const auto state = metadata.wait_for(std::chrono::milliseconds(300));
            if (state != winrt::Windows::Foundation::AsyncStatus::Completed) {
                if (state == winrt::Windows::Foundation::AsyncStatus::Started) metadata.Cancel();
                continue;
            }
            const auto properties = metadata.GetResults();
            const auto timeline = candidate.GetTimelineProperties();
            const auto stamp = timeline.LastUpdatedTime();
            const double duration = std::chrono::duration<double>(timeline.EndTime() - timeline.StartTime()).count();
            const double position = std::chrono::duration<double>(timeline.Position() - timeline.StartTime()).count();
            const double age = std::chrono::duration<double>(winrt::clock::now() - stamp).count();
            if (stamp.time_since_epoch().count() <= 0 || age < -1 || duration <= 0 ||
                duration > 86400 || position < 0 || position > duration + .25) continue;
            NeteaseReading sample;
            sample.at = GetTickCount64();
            auto& media = sample.media;
            media.playing = status == Status::Playing;
            if (media.playing) {
                if (const auto rate = playback.PlaybackRate()) sample.rate = rate.Value();
                if (!std::isfinite(sample.rate) || sample.rate <= 0 || sample.rate > 8 ||
                    position + age * sample.rate > duration + 1.0) continue;
            }
            media.title = Safe(properties.Title());
            media.artist = Safe(properties.Artist());
            if(system_media::Filtered(app,media.title,media.artist,Safe(properties.AlbumTitle()),
                    Safe(properties.Subtitle()),Safe(properties.AlbumArtist()),Kind::Music))continue;
            if (media.title.empty() || media.title.size() > 512 || media.artist.size() > 512) continue;
            media.app = text::Utf8(app);
            media.session = std::hash<std::wstring>{}(app);
            media.id = "netease:" + std::to_string(std::hash<std::wstring>{}(media.title + L"\n" + media.artist));
            media.available = true;
            media.positionKnown = true;
            media.duration = duration;
            media.position = std::min(duration, position + (media.playing ? std::max(0.0, age) * sample.rate : 0.0));
            if (media.playing) return sample;
            paused = std::move(sample);
        } catch (...) { /* Another session may still be valid. */ }
    }
    return paused;
}
std::string Thumbnail(GlobalSystemMediaTransportControlsSessionMediaProperties const& properties) {
    try {
        auto reference = properties.Thumbnail();
        if (!reference) return {};
        auto stream = Await(reference.OpenReadAsync());
        // Some players report Size() 0 for their thumbnail stream; read in chunks.
        auto reader = winrt::Windows::Storage::Streams::DataReader(stream.GetInputStreamAt(0));
        reader.InputStreamOptions(winrt::Windows::Storage::Streams::InputStreamOptions::Partial);
        std::vector<std::uint8_t> bytes;
        for (;;) {
            const auto count = Await(reader.LoadAsync(64 * 1024));
            if (!count) break;
            const auto offset = bytes.size();
            if (offset + count > 2 * 1024 * 1024) return {};
            bytes.resize(offset + count);
            reader.ReadBytes(winrt::array_view<std::uint8_t>(bytes.data() + offset, bytes.data() + offset + count));
        }
        if (bytes.size() < 8) return {};
        DWORD encoded = 0;
        if (!CryptBinaryToStringA(bytes.data(), static_cast<DWORD>(bytes.size()), CRYPT_STRING_BASE64 | CRYPT_STRING_NOCRLF,
                                  nullptr, &encoded))
            return {};
        std::string text(encoded, '\0');
        if (!CryptBinaryToStringA(bytes.data(), static_cast<DWORD>(bytes.size()), CRYPT_STRING_BASE64 | CRYPT_STRING_NOCRLF,
                                  text.data(), &encoded))
            return {};
        text.resize(encoded);
        const bool png = bytes[0] == 0x89 && bytes[1] == 'P';
        return std::string(png ? "data:image/png;base64," : "data:image/jpeg;base64,") + text;
    } catch (...) { return {}; }
}
}  // namespace

// Windows media sessions are queried on a private MTA worker: the WinRT calls
// block, and must never stall the UI thread or a game's input.
struct SystemMediaSession::Impl {
    std::mutex mutex;
    std::condition_variable wake;
    std::optional<dynamic_island::Media> latest;
    Caps latestControls;
    double latestRate=1;
    struct Request {
        Command command;
        ExternalMediaTarget target;
        ULONGLONG queuedAt;
        std::uint64_t revision=0;
        double seconds=0;
        int repeat=-1;
    };
    bool Fresh(const ExternalMediaTarget& expected, ULONGLONG now) const {
        return !stop&&latest&&latest->available&&expected.Valid()&&Target(*latest)==expected&&now-latestAt<=3000;
    }
    bool Queue(const Request& request){
        if(!Fresh(request.target,request.queuedAt)||!latestControls.Supports(request.command))return false;
        if(request.command==Command::Seek&&(!std::isfinite(request.seconds)||request.seconds<0||
            !latest->positionKnown||latest->duration<=0||request.seconds>latest->duration))return false;
        if(request.command==Command::Repeat&&!system_media::RepeatValue(request.repeat))return false;
        if(request.command==Command::Seek||request.command==Command::Repeat){
            controls.erase(std::remove_if(controls.begin(),controls.end(),[&](const Request& q){
                return q.command==request.command&&q.target==request.target;
            }),controls.end());
        }
        if(controls.size()>=32)return false;
        controls.push_back(request);requested=request.queuedAt;wake.notify_one();return true;
    }
    bool Skip(dynamic_island::Action action,const ExternalMediaTarget& target){
        using Action=dynamic_island::Action;
        if(action!=Action::Previous&&action!=Action::Next)return false;
        return Queue({action==Action::Previous?Command::Previous:Command::Next,target,GetTickCount64()});
    }
    std::deque<Request> controls;
    ExternalMediaPlaybackIntent playbackIntent;
    // After a control the player changes state within a few hundred ms:
    // read every 100 ms for a while so the island confirms it at once.
    ULONGLONG fastUntil = 0;
    bool stop = false, done = false;
    // Queries run only while the island asks for snapshots (it is enabled).
    ULONGLONG requested = 0;
    ULONGLONG latestAt = 0;  // when latest was read
    std::optional<NeteaseReading> netease;
    bool lyricRequested = false;
    ULONGLONG lyricRequestedAt = 0;

    void Run() {
        winrt::init_apartment(winrt::apartment_type::multi_threaded);
        {
            GlobalSystemMediaTransportControlsSessionManager manager{nullptr};
            Session selected{nullptr};
            std::uint64_t serial=0;
            std::string artworkKey;
            std::string artwork;
            for (;;) {
                std::deque<Request> pending;
                bool queryLyrics = false, queryCurrent = false, releaseCurrent = false;
                {
                    std::unique_lock lock(mutex);
                    const auto interval = GetTickCount64() < fastUntil ? std::chrono::milliseconds(100) : std::chrono::milliseconds(1000);
                    wake.wait_for(lock, interval, [this] { return stop || !controls.empty() || lyricRequested; });
                    if (stop) break;
                    pending.swap(controls);
                    const auto now = GetTickCount64();
                    if (now - lyricRequestedAt > 3000) netease.reset();
                    const bool currentIdle = pending.empty() && (!requested || now - requested > 3000);
                    if (currentIdle && !lyricRequested && now - lyricRequestedAt > 3000) {
                        // No widgets are asking. Drop both artwork copies and
                        // the WinRT objects before parking the worker. Never
                        // perform WinRT releases while holding the UI's lock.
                        latest.reset();
                        const auto last = requested;
                        lock.unlock();
                        std::string{}.swap(artworkKey);
                        std::string{}.swap(artwork);
                        selected = nullptr;
                        manager = nullptr;
                        lock.lock();
                        wake.wait(lock, [this, last] { return stop || !controls.empty() || requested != last || lyricRequested; });
                        if (stop) break;
                        pending.swap(controls);
                    }
                    // Playback actions run first. The pending flag wakes the
                    // next pass immediately after those actions are delivered.
                    if (pending.empty()) queryLyrics = std::exchange(lyricRequested, false);
                    const auto tick = GetTickCount64();
                    queryCurrent = !pending.empty() || (requested && tick - requested <= 3000);
                    if (!queryCurrent) { latest.reset(); releaseCurrent = true; }
                    else if (queryLyrics && pending.empty() && tick >= fastUntil && tick - latestAt < 750)
                        queryCurrent = false; // lyric-only wake, keep the normal session at its own cadence
                }
                if (releaseCurrent) {
                    std::string{}.swap(artworkKey);
                    std::string{}.swap(artwork);
                    selected = nullptr;
                }
                try {
                    if (!manager) manager = Await(Sessions::RequestAsync(),1200);
                    if (queryLyrics) {
                        std::optional<NeteaseReading> sample;
                        try { sample = ReadNetease(manager); } catch (...) {}
                        std::lock_guard lock(mutex);
                        netease = std::move(sample);
                    }
                    if (!queryCurrent) continue;
                    // All operations are bound to the object retained by this
                    // worker, never to an unrelated newly foreground session.
                    for(const auto& request:pending){
                        try {Dispatch(manager,selected,serial,request);}catch(...){ /* a player closed */ }
                    }
                    if(!pending.empty()){std::lock_guard lock(mutex);fastUntil=GetTickCount64()+1500;}
                    auto chosen=Select(manager,selected);
                    std::optional<dynamic_island::Media> media;
                    Caps capabilities;
                    double rate=1;
                    if(chosen){
                        if(!selected||selected!=chosen->session){selected=chosen->session;++serial;}
                        auto& row=chosen->media;
                        Identify(row,serial);
                        if(artworkKey!=row.id||artwork.empty()){
                            artworkKey=row.id;
                            artwork=Thumbnail(chosen->properties);
                        }
                        row.artwork=artwork;
                        capabilities=chosen->controls;
                        rate=chosen->rate;
                        media=std::move(row);
                    }else{
                        selected=nullptr;
                        std::string{}.swap(artworkKey);std::string{}.swap(artwork);
                    }
                    std::lock_guard lock(mutex);
                    latestControls=capabilities;latestRate=rate;latest=std::move(media);
                    latestAt = GetTickCount64();
                    const auto target = latest && latest->available
                        ? std::optional<ExternalMediaTarget>(Target(*latest)) : std::nullopt;
                    playbackIntent.Observe(target, latest && latest->playing, latestAt);
                } catch (...) {
                    manager = nullptr;selected=nullptr;
                    std::lock_guard lock(mutex);
                    if (queryLyrics && !queryCurrent) netease.reset();
                    if (queryCurrent) {
                        latest.reset();
                        playbackIntent.Observe(std::nullopt, false, GetTickCount64());
                    }
                }
            }
        }
        winrt::uninit_apartment();
    }

    struct Candidate {
        Session session{nullptr};
        Properties properties{nullptr};
        dynamic_island::Media media{};
        Caps controls{};
        int rank=-1;
        double rate=1;
    };
    static ExternalMediaTarget Target(const dynamic_island::Media& media) {
        return ExternalMediaTargetOf(media.session,media.id);
    }
    static void Identify(dynamic_island::Media& media,std::uint64_t serial){
        // One process or AppUserModelID can expose multiple browser tabs.
        // Keep an opaque worker-issued serial, not a raw COM pointer.
        media.session=serial;
        media.id="system:"+std::to_string(serial)+":"+
            std::to_string(std::hash<std::wstring>{}(media.title+L"\n"+media.artist));
    }
    static std::optional<Candidate> Read(const Session& session,bool current,bool held){
        if(!session)return {};
        const auto source=Safe(session.SourceAppUserModelId());
        if(source.empty()||source.size()>1024||system_media::DouyinApp(system_media::Fold(source)))return {};
        const auto info=session.GetPlaybackInfo();
        if(!info)return {};
        const auto status=info.PlaybackStatus();
        if(status!=Status::Playing&&status!=Status::Paused)return {};
        const auto properties=Await(session.TryGetMediaPropertiesAsync());
        if(!properties)return {};
        Candidate row;row.session=session;row.properties=properties;
        auto& media=row.media;
        media.title=Safe(properties.Title());media.artist=Safe(properties.Artist());
        if(system_media::Trim(media.title).empty()||media.title.size()>512||media.artist.size()>512)return {};
        Kind kind=Kind::Unknown;
        try {
            auto type=properties.PlaybackType();
            if(!type)type=info.PlaybackType();
            if(type){
                switch(type.Value()){
                case Type::Music:kind=Kind::Music;break;
                case Type::Video:kind=Kind::Video;break;
                case Type::Image:kind=Kind::Image;break;
                default:break;
                }
            }
        }catch(...){}
        if(system_media::Filtered(source,media.title,media.artist,Safe(properties.AlbumTitle()),
                                  Safe(properties.Subtitle()),Safe(properties.AlbumArtist()),kind))return {};
        media.app=text::Utf8(source);
        if(media.app.empty())return {};
        media.available=true;media.playing=status==Status::Playing;
        row.rank=system_media::Rank(source,kind,media.playing,current,held);
        if(row.rank<0)return {};
        return row;
    }
    static void Fill(Candidate& row){
        auto& media=row.media;
        const auto playback=row.session.GetPlaybackInfo();
        if(!playback)throw winrt::hresult_error(E_FAIL);
        try{
            if(const auto rate=playback.PlaybackRate()){
                const auto value=rate.Value();
                if(std::isfinite(value)&&value>=0&&value<=8)row.rate=value;
            }
        }catch(...){}
        try {
            const auto timeline=row.session.GetTimelineProperties();
            if(timeline){
                const auto stamp=timeline.LastUpdatedTime();
                const auto age=std::chrono::duration<double>(winrt::clock::now()-stamp).count();
                const auto reading=ReadMediaTimeline(
                    std::chrono::duration<double>(timeline.EndTime()-timeline.StartTime()).count(),
                    std::chrono::duration<double>(timeline.Position()-timeline.StartTime()).count(),
                    age>0?age*row.rate:age,stamp.time_since_epoch().count()>0,media.playing);
                media.duration=reading.duration;media.position=reading.position;media.positionKnown=reading.known;
            }
        } catch(...){ /* A missing timeline must not hide a valid title. */ }
        try {
            auto& flags=row.controls;
            const auto controls=playback.Controls();
            if(!controls)return;
            flags.play=controls.IsPlayEnabled();flags.pause=controls.IsPauseEnabled();
            flags.toggle=controls.IsPlayPauseToggleEnabled();
            flags.previous=controls.IsPreviousEnabled();flags.next=controls.IsNextEnabled();
            media.canPrevious=flags.previous;media.canNext=flags.next;
            media.canToggle=flags.toggle||(media.playing?flags.pause:flags.play);
            media.canControl=media.canPrevious||media.canNext||media.canToggle;
            media.canSeek=flags.canSeek=media.positionKnown&&media.duration>0&&controls.IsPlaybackPositionEnabled();
            if(const auto repeat=playback.AutoRepeatMode()){
                const auto value=static_cast<int>(repeat.Value());
                if(system_media::RepeatValue(value)){
                    media.repeatMode=flags.repeatMode=value;
                    media.canRepeat=flags.canRepeat=controls.IsRepeatEnabled();
                }
            }
        }catch(...){ /* Optional controls remain disabled. */ }
    }
    static std::optional<Candidate> Select(const Sessions& manager,const Session& previous){
        if(!manager)return {};
        Session current{nullptr};
        try{current=manager.GetCurrentSession();}catch(...){}
        std::optional<Candidate> best;
        for(const auto& source:manager.GetSessions()){
            try{
                auto row=Read(source,source==current,source==previous);
                if(!row||(best&&row->rank<=best->rank))continue;
                best=std::move(row);
            }catch(...){ /* Closed, filtered or slow players never block other candidates. */ }
        }
        if(best)Fill(*best);
        return best;
    }
    void Dispatch(const Sessions& manager,const Session& selected,std::uint64_t serial,const Request& request){
        if(!selected||!manager||serial!=request.target.session)return;
        bool listed=false;
        for(const auto& current:manager.GetSessions())if(current==selected){listed=true;break;}
        if(!listed)return;
        auto current=Read(selected,false,true);
        if(!current)return; // Including the same browser tab navigated to Douyin.
        Identify(current->media,serial);Fill(*current);
        const auto now=GetTickCount64();
        if(!system_media::CanIssue(request.target.session,request.target.id,
             current->media.session,current->media.id,current->controls,request.command,
             now-request.queuedAt,listed,false))return;
        const auto command=request.command;
        if(command==Command::Play||command==Command::Pause){
            std::lock_guard lock(mutex);
            if(stop||!playbackIntent.IsCurrent({request.revision,request.target,command==Command::Play},now))return;
        }
        switch(command){
        case Command::Play:
            if(!current->media.playing){
                if(current->controls.play)Await(selected.TryPlayAsync(),800);
                else Await(selected.TryTogglePlayPauseAsync(),800);
            }
            break;
        case Command::Pause:
            if(current->media.playing){
                if(current->controls.pause)Await(selected.TryPauseAsync(),800);
                else Await(selected.TryTogglePlayPauseAsync(),800);
            }
            break;
        case Command::Previous:Await(selected.TrySkipPreviousAsync(),800);break;
        case Command::Next:Await(selected.TrySkipNextAsync(),800);break;
        case Command::Repeat:
            if(system_media::RepeatValue(request.repeat))
                Await(selected.TryChangeAutoRepeatModeAsync(static_cast<RepeatMode>(request.repeat)),800);
            break;
        case Command::Seek:{
            const auto tl=selected.GetTimelineProperties();
            std::int64_t ticks=0;
            if(tl&&system_media::SeekTicks(request.seconds,tl.StartTime().count(),tl.EndTime().count(),
                tl.MinSeekTime().count(),tl.MaxSeekTime().count(),ticks))
                Await(selected.TryChangePlaybackPositionAsync(ticks),800);
            break;
        }
        }
    }

};

SystemMediaSession::SystemMediaSession() : impl_(std::make_shared<Impl>()) {}
bool SystemMediaSession::IsNetease(const std::string& app) {
    return NeteaseSource(text::Wide(app));
}
bool SystemMediaSession::EnsureWorkerLocked() {
    if (impl_->stop) return false;
    if (worker_.joinable()) return true;
    try {
        worker_ = std::thread([state = impl_] {
            state->Run();
            { std::lock_guard lock(state->mutex); state->done = true; }
            state->wake.notify_all();
        });
        return true;
    } catch (...) { return false; }
}
SystemMediaSession::~SystemMediaSession() {
    if (!worker_.joinable()) return;
    std::unique_lock lock(impl_->mutex);
    impl_->stop = true;
    impl_->wake.notify_all();
    // WinRT media calls have no timeout. If the media service hangs, leave the
    // worker (it owns its state) rather than stall exit.
    const bool finished = impl_->wake.wait_for(lock, std::chrono::milliseconds(1500), [this] { return impl_->done; });
    lock.unlock();
    if (finished) worker_.join();
    else worker_.detach();
}
std::optional<dynamic_island::Media> SystemMediaSession::Snapshot() {
    std::lock_guard lock(impl_->mutex);
    if (!EnsureWorkerLocked()) return {};
    const auto previous = impl_->requested;
    impl_->requested = GetTickCount64();
    if (impl_->requested - previous > 3000) impl_->wake.notify_one();
    // A blocked provider cannot extend an obsolete playback lease forever.
    if (impl_->requested-impl_->latestAt>3000)return {};
    auto media = impl_->latest;
    const auto target = media && media->available
        ? std::optional<ExternalMediaTarget>(Impl::Target(*media)) : std::nullopt;
    impl_->playbackIntent.Observe(target, media && media->playing, impl_->requested);
    if (media && target) {
        media->playing = impl_->playbackIntent.Project(*target, media->playing, impl_->requested);
        media->canToggle=impl_->latestControls.Supports(media->playing?Command::Pause:Command::Play);
    }
    // Read up to a second ago: carry a playing position forward to now.
    if (media && media->playing && media->positionKnown)
        media->position = std::min(media->duration > 0 ? media->duration : 604800.0,
            media->position + static_cast<double>(impl_->requested - impl_->latestAt) * impl_->latestRate / 1000);
    // QQ Music and the like publish no timeline: read it from their window.
    if (media && !media->positionKnown)
        if (const auto reading = position_.Read(media->app, media->title, media->playing)) {
            media->position = reading->position;
            media->duration = reading->duration;
            media->positionKnown = true;
        }
    return media;
}
std::optional<dynamic_island::Media> SystemMediaSession::NeteaseSnapshot() {
    std::lock_guard lock(impl_->mutex);
    if (!EnsureWorkerLocked()) return {};
    const auto now = GetTickCount64();
    if (!impl_->lyricRequestedAt || now - impl_->lyricRequestedAt >= 350) {
        impl_->lyricRequestedAt = now;
        impl_->lyricRequested = true;
        impl_->wake.notify_one();
    }
    if (!impl_->netease || now - impl_->netease->at > 2000) return {};
    auto media = impl_->netease->media;
    if (media.playing) {
        media.position += static_cast<double>(now - impl_->netease->at) * impl_->netease->rate / 1000;
        if (media.position > media.duration + .25) return {};
        media.position = std::min(media.duration, media.position);
    }
    return media;
}
void SystemMediaSession::Control(dynamic_island::Action action) {
    std::lock_guard lock(impl_->mutex);
    if(impl_->latest)impl_->Skip(action,Impl::Target(*impl_->latest));
}
bool SystemMediaSession::Control(dynamic_island::Action action,std::uint64_t session,std::string_view id){
    std::lock_guard lock(impl_->mutex);
    return impl_->Skip(action,ExternalMediaTargetOf(session,id));
}
bool SystemMediaSession::Seek(std::uint64_t session,std::string_view id,double seconds){
    std::lock_guard lock(impl_->mutex);
    return impl_->Queue({Command::Seek,ExternalMediaTargetOf(session,id),GetTickCount64(),0,seconds});
}
bool SystemMediaSession::Repeat(std::uint64_t session,std::string_view id,int mode){
    std::lock_guard lock(impl_->mutex);
    return impl_->Queue({Command::Repeat,ExternalMediaTargetOf(session,id),GetTickCount64(),0,0,mode});
}
system_media::Capabilities SystemMediaSession::Capabilities(std::uint64_t session,std::string_view id) const {
    std::lock_guard lock(impl_->mutex);
    return impl_->Fresh(ExternalMediaTargetOf(session,id),GetTickCount64())?impl_->latestControls:Caps{};
}
std::optional<dynamic_island::Media> SystemMediaSession::SetPlaying(
    std::uint64_t session, std::string_view id, bool playing) {
    std::optional<dynamic_island::Media> result;
    {
        std::lock_guard lock(impl_->mutex);
        if (impl_->stop || !impl_->latest || !impl_->latest->available ||
            GetTickCount64() - impl_->latestAt > 3000) return {};
        const auto target = ExternalMediaTargetOf(session, id);
        const auto observed = Impl::Target(*impl_->latest);
        const auto command=playing?Command::Play:Command::Pause;
        if (target != observed || !impl_->latestControls.Supports(command)) return {};

        impl_->controls.erase(std::remove_if(impl_->controls.begin(), impl_->controls.end(),
            [](const auto& request) { return request.command==Command::Play||request.command==Command::Pause; }), impl_->controls.end());
        if (impl_->controls.size() >= 32) return {};
        const auto now = GetTickCount64();
        const auto intent = impl_->playbackIntent.Set(target, observed, playing, now);
        if (!intent) return {};
        impl_->controls.push_back({command,target,now,intent->revision});
        impl_->fastUntil = now + 1500;
        impl_->requested = now;

        result = impl_->latest;
        result->playing = impl_->playbackIntent.Project(target, result->playing, impl_->requested);
        result->canToggle=impl_->latestControls.Supports(result->playing?Command::Pause:Command::Play);
    }
    impl_->wake.notify_all();
    return result;
}
}
