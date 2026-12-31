#include "apps/shell/external_lyrics.h"
#include "apps/shell/brim_lyrics.h"
#include "apps/shell/ypm_netease.h"
#include "platform/windows/music_online_provider.h"
#include "platform/windows/text_util.h"
#include "core/music/music_online_lyrics.h"
#include <windows.h>
#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <condition_variable>
#include <cwctype>
#include <deque>
#include <map>
#include <mutex>
#include <optional>

namespace lume::shell {

std::wstring LyricLineAt(const std::vector<music::LyricLine>& lines, double position) {
    const music::LyricLine* current = nullptr;
    for (const auto& line : lines) { if (line.startTime > position + .15) break; current = &line; }
    if (!current) return {};
    const auto end = current->endTime > current->startTime ? current->endTime : current->startTime + 8;
    if (position > end + 3) return {};
    return text::Wide(current->fullText);
}

dynamic_island::LyricCues LyricCuesOf(const std::vector<music::LyricLine>& lines) {
    if (lines.empty()) return nullptr;
    auto cues = std::make_shared<std::vector<dynamic_island::LyricCue>>();
    cues->reserve(lines.size());
    // BrimDeck.Core/Lyrics.cs, WithoutShortGaps (Apache-2.0). Suppress brief
    // blank markers, but keep explicit instrumental breaks and the final stop.
    std::size_t nextText = 0;
    bool any = false;
    for (std::size_t i = 0; i < lines.size(); ++i) {
        const auto& line = lines[i];
        if (line.fullText.empty()) {
            nextText = std::max(nextText, i + 1);
            while (nextText < lines.size() && lines[nextText].fullText.empty()) ++nextText;
            if (nextText < lines.size() && lines[nextText].startTime - line.startTime < 5.) {
                if (!cues->empty() && cues->back().end == line.startTime)
                    cues->back().end = lines[nextText].startTime;
                continue;
            }
        } else any = true;
        const double next = i + 1 < lines.size() ? lines[i + 1].startTime : line.startTime + 8;
        dynamic_island::LyricCue cue{line.startTime, line.endTime > line.startTime ? line.endTime : next, text::Wide(line.fullText)};
        cue.words.reserve(line.words.size());
        for(const auto& word:line.words)
            cue.words.push_back({word.startTime,word.endTime,text::Wide(word.text)});
        cues->push_back(std::move(cue));
    }
    return any ? cues : nullptr;
}

namespace {
using music::auth::Json;
using music::auth::Provider;

// Adapted from BrimDeck.Core/Lyrics.cs, MatchText and ArtistNames (Apache-2.0).
// Keep version remarks: live and studio recordings have different timing.
std::wstring Normal(std::wstring_view value) {
    std::wstring result;
    for (const wchar_t c : value) {
        if (std::iswspace(c) || std::iswpunct(c) || c == L'·' || c == L'・' || c == L'、' ||
            c == L'（' || c == L'）' || c == L'【' || c == L'】' || c == L'《' || c == L'》') continue;
        result.push_back(static_cast<wchar_t>(std::towlower(c)));
    }
    if (std::any_of(result.begin(), result.end(), [](wchar_t c) { return c >= 0x3400 && c <= 0xfaff; })) {
        std::wstring simplified(result.size(), L'\0');
        const auto length = static_cast<int>(result.size());
        if (LCMapStringEx(L"zh-CN", LCMAP_SIMPLIFIED_CHINESE, result.data(), length,
                          simplified.data(), length, nullptr, nullptr, 0) == length) return simplified;
    }
    return result;
}
bool Separator(wchar_t c) {
    return c==L'/'||c==L'／'||c==L','||c==L'，'||c==L'、'||c==L'&'||c==L'＆'||c==L';'||c==L'；';
}
std::wstring SplitFeatured(std::wstring_view value) {
    std::wstring text(value);
    for (auto pos = text.find_first_of(L"fF"); pos != text.npos; pos = text.find_first_of(L"fF", pos + 1)) {
        if (!pos || !std::iswspace(text[pos - 1])) continue;
        const auto end = text.find_first_of(L" \t", pos);
        if (end == text.npos) break;
        auto token = text.substr(pos, end - pos);
        for (auto& c : token) c = static_cast<wchar_t>(std::towlower(c));
        if (token == L"feat" || token == L"feat." || token == L"ft" || token == L"ft." || token == L"featuring")
            text.replace(pos, end - pos, L"/");
    }
    return text;
}
std::wstring SearchArtists(std::wstring_view value) {
    std::wstring result;
    bool space=false;
    for(const auto ch:SplitFeatured(value)){
        if(Separator(ch)||std::iswspace(ch)){space=!result.empty();continue;}
        if(space)result.push_back(L' ');
        result.push_back(ch);space=false;
    }
    return result;
}
std::vector<std::wstring> Artists(std::wstring_view value) {
    std::vector<std::wstring> result;
    std::wstring part;
    auto all = SplitFeatured(value);
    all.push_back(L'/');
    for (const wchar_t c : all) {
        if (Separator(c)) {
            if (auto n = Normal(part); !n.empty()) {
                if(n==L"jay")n=L"周杰伦";
                result.push_back(std::move(n));
            }
            part.clear();
        } else part.push_back(c);
    }
    std::sort(result.begin(),result.end());
    result.erase(std::unique(result.begin(),result.end()),result.end());
    return result;
}

struct Request { std::string key; std::wstring title, artist; double duration = 0; std::uint64_t generation = 0; std::string songId{}; };

// BrimDeck FitOf accepts title + duration when a player omits the artist.
// Only use this fallback if the matching results agree on the artist.
struct Candidate { std::string id; double length = 0, score = 0; std::string artwork; };
std::optional<Candidate> Match(const Json& page, const Request& request, std::string_view skip = {}) {
    if (!page.is_object() || !page.contains("tracks") || !page["tracks"].is_array()) return {};
    const auto title = Normal(request.title);
    const auto artists = Artists(request.artist);
    if(title.empty()||(artists.empty()&&(!request.artist.empty()||request.duration<=1)))return {};
    std::vector<std::wstring> inferredArtists;
    std::optional<Candidate> best;
    for (const auto& item : page["tracks"]) {
        if (!item.is_object() || !item.contains("id") || !item["id"].is_string() || !item.contains("title") ||
            !item["title"].is_string()||!item.contains("artist")||!item["artist"].is_string()||
            ypm::CatalogId(item["id"].get_ref<const std::string&>()).empty()) continue;
        if (!skip.empty() && ypm::CatalogId(item["id"].get_ref<const std::string&>()) == skip) continue;
        const auto raw = text::Wide(item["title"].get<std::string>());
        if (Normal(raw) != title) continue;
        // "A / B" (player) and "B, A" (catalog) are equivalent. A alone or
        // A with an unrelated collaborator must not select another recording.
        auto credited=Artists(text::Wide(item["artist"].get_ref<const std::string&>()));
        if(credited.empty()||(!artists.empty()&&credited!=artists))continue;
        double score = 0;
        if (raw.find_first_of(L"(（[【") != raw.npos && request.title.find_first_of(L"(（[【") == std::wstring::npos) score += 20;
        if(item.contains("duration")&&!item["duration"].is_number())continue;
        const double length = item.value("duration", 0.0);
        if(!std::isfinite(length)||length<0||length>86400)continue;
        if (request.duration > 1 && length > 1) {
            const double gap = std::abs(length - request.duration);
            if (gap > 2) continue; // BrimDeck FitOf: allow rounded player durations.
            score += gap;
        } else if (request.duration > 1) score += 9;
        if(artists.empty()){
            if(length<=1)continue;
            if(!inferredArtists.empty()&&inferredArtists!=credited)return {};
            inferredArtists=std::move(credited);
        }
        if (!best || score < best->score) {
            std::string artwork;
            if(item.contains("artwork")&&item["artwork"].is_string())
                artwork=item["artwork"].get<std::string>();
            best=Candidate{item["id"].get<std::string>(),length,score,std::move(artwork)};
        }
    }
    return best;
}

// Production and the isolated transport test share all request construction.
// The injected exchange is the only boundary between catalog code and I/O.
std::vector<music::LyricLine> LookupText(const Request& request,const music::auth::Cancelled& cancelled,
                                         const music::auth::Exchange& exchange,Candidate* selected=nullptr){
    if(!exchange||cancelled()||(request.artist.empty()&&request.duration<=1))return {};
    const auto query=text::Utf8(request.artist.empty()?request.title:request.title+L" "+SearchArtists(request.artist));
    if(query.empty()||query.size()>512)return {};
    const auto page=music::online::Execute(Provider::Netease,"search",{{"query",query},{"limit",10}},nullptr,cancelled,exchange);
    // Like BrimDeck's FindNetease, try a second matching release when the
    // first has no lyrics. Only retry with a verified duration and unique ID.
    auto match = Match(page, request);
    for (int attempt = 0; match && attempt < 2; ++attempt) {
        if (cancelled()) return {};
        const auto payload = ypm::RequestLyrics(match->id, cancelled, exchange);
        if (cancelled()) return {};
        auto lines = ypm::Parse(payload, match->length > 0 ? match->length : request.duration).lines;
        if (selected && (!attempt || !lines.empty())) *selected = *match;
        if (!lines.empty()) return lines;
        if (attempt || request.duration <= 1 || (payload.contains("pureMusic") && payload["pureMusic"] == true)) break;
        match = Match(page, request, ypm::CatalogId(match->id));
        if (!match || match->length <= 1) break;
    }
    return {};
}
}  // namespace

struct ExternalLyrics::Impl {
    std::mutex mutex;
    std::condition_variable wake;
    std::atomic<bool> stop{false};
    bool done = false;
    std::optional<Request> pending;
    std::atomic<std::uint64_t> generation{0};
    // Results by track, oldest first out. A network failure retries after a minute.
    struct Entry {
        dynamic_island::LyricCues cues;
        bool failed=false;
        ULONGLONG at=0;
        double duration=0;
        std::string thumbnail,artwork;
    };
    std::map<std::string, Entry> cache;
    std::deque<std::string> order;

    // UI-thread state: the current track. Position always belongs to the player.
    std::string key;
    bool requested = false;
    std::atomic<std::uint64_t> coverGeneration{0};
    bool coverBusy=false;
    struct CoverJob {
        std::shared_ptr<Impl> owner;
        std::string key,url;
        std::uint64_t token;
    };
    static void CALLBACK ReadCover(PTP_CALLBACK_INSTANCE,void* raw) noexcept{
        std::unique_ptr<CoverJob> job(static_cast<CoverJob*>(raw));
        const auto& state=job->owner;
        const auto cancelled=[&]{return state->stop||state->coverGeneration.load()!=job->token;};
        std::string data;
        try{if(!cancelled())data=ypm::RequestCover(job->url,cancelled);}catch(...){}
        std::lock_guard guard(state->mutex);
        state->coverBusy=false;
        if(cancelled()||state->key!=job->key)return;
        const auto found=state->cache.find(job->key);
        if(found==state->cache.end()||found->second.thumbnail!=job->url)return;
        found->second.artwork=std::move(data);
        found->second.thumbnail.clear(); // No polling loop on missing artwork.
    }
    // Called with mutex held after the lyric result has already been published.
    // One bounded, optional pool job cannot delay text for a later selection.
    void QueueCover(const std::shared_ptr<Impl>& owner,const std::string& url){
        if(coverBusy||url.empty())return;
        auto job=std::make_unique<CoverJob>(CoverJob{owner,key,url,++coverGeneration});
        if(TrySubmitThreadpoolCallback(ReadCover,job.get(),nullptr)){
            coverBusy=true;
            job.release();
        }
    }

    // Independent from text, including on pause, local LRC and instrumentals.
    struct Album {
        std::string key,art;
        std::atomic<bool> cancelled{false},done{false};
        ULONGLONG completed=0;
    };
    std::shared_ptr<Album> album;

    std::vector<music::LyricLine> Find(const Request& request,Candidate& selected) {
        const auto cancelled = [this, g = request.generation] { return stop || generation.load() != g; };
        if(cancelled())return {};
        const auto lyrics=platform::windows::InvokeBrim({{"op","lookup"},{"songId",request.songId},
            {"title",text::Utf8(request.title)},{"artist",text::Utf8(request.artist)},{"durationMs",request.duration*1000.}});
        if(cancelled()||lyrics.value("instrumental",false))return {};
        auto lines=BrimLines(lyrics,request.duration);
        if(!lines.empty())return lines;
        return LookupText(request,cancelled,music::auth::SendHttp,&selected);
    }
    void Run() {
        for (;;) {
            Request request;
            {
                std::unique_lock lock(mutex);
                wake.wait(lock, [this] { return stop || pending; });
                if (stop) return;
                request = std::move(*pending);
                pending.reset();
            }
            Entry entry;
            Candidate selected;
            try { entry.cues = LyricCuesOf(Find(request,selected)); }
            catch (...) { entry.failed = true; }
            entry.duration=selected.length;
            entry.thumbnail=std::move(selected.artwork);
            // A lookup cut short by a newer track is not a result.
            // A valid no-match is cached separately from a connection failure.
            entry.at = GetTickCount64();
            std::lock_guard lock(mutex);
            if (stop) return;
            if(generation.load()!=request.generation)continue;
            if (!cache.count(request.key)) {
                order.push_back(request.key);
                while (order.size() > 12) { cache.erase(order.front()); order.pop_front(); }
            }
            cache[request.key] = std::move(entry);
        }
    }
};

ExternalLyrics::ExternalLyrics() : impl_(std::make_shared<Impl>()) {}
ExternalLyrics::~ExternalLyrics() {
    if(impl_->album)impl_->album->cancelled=true;
    if (!worker_.joinable()) return;
    std::unique_lock lock(impl_->mutex);
    impl_->stop = true;
    ++impl_->generation;
    impl_->wake.notify_all();
    // A lookup blocked on the network must not stall exit; the worker owns its state.
    const bool finished = impl_->wake.wait_for(lock, std::chrono::milliseconds(1500), [this] { return impl_->done; });
    lock.unlock();
    if (finished) worker_.join();
    else worker_.detach();
}

void ExternalLyrics::ApplyCover(dynamic_island::Media& media) {
    auto& album=impl_->album; // Only the UI thread swaps this pointer.
    if(!media.available||!media.artwork.empty()||ypm::CatalogId(media.neteaseSongId).empty())return;
    const auto key=media.neteaseSongId+"\n"+media.neteaseCover;
    if(album&&album->key==key){
        if(!album->done)return;
        if(!album->art.empty()){media.artwork=album->art;return;}
        if(GetTickCount64()-album->completed<60000)return;
    }
    if(album)album->cancelled=true;
    album=std::make_shared<Impl::Album>();album->key=key;
    try{
        std::thread([job=album,url=media.neteaseCover,id=media.neteaseSongId]{
            try{
                const auto cancelled=[&]{return job->cancelled.load();};
                if(!url.empty())job->art=ypm::RequestCover(url,cancelled);
                if(!cancelled()&&job->art.empty()){
                    const auto detail=platform::windows::InvokeBrim({{"op","cover"},{"songId",id}});
                    const auto alt=detail.value("artwork","");
                    if(!alt.empty()&&alt!=url&&!cancelled())job->art=ypm::RequestCover(alt,cancelled);
                }
            }catch(...){}
            job->completed=GetTickCount64();
            job->done=true;
        }).detach();
    }catch(...){album.reset();}
}

void ExternalLyrics::Clear(bool keepCover) {
    auto& s = *impl_;
    if(!keepCover&&s.album){s.album->cancelled=true;s.album.reset();}
    std::lock_guard lock(s.mutex);
    if (!s.key.empty()){++s.generation;++s.coverGeneration;}
    s.key.clear();
    s.requested = false;
    s.pending.reset();
}

dynamic_island::LyricCues ExternalLyrics::Matched() const{
    std::lock_guard guard(impl_->mutex);
    const auto entry=impl_->cache.find(impl_->key);
    return entry==impl_->cache.end()?nullptr:entry->second.cues;
}
double ExternalLyrics::Duration() const{
    std::lock_guard guard(impl_->mutex);
    const auto entry=impl_->cache.find(impl_->key);
    return entry==impl_->cache.end()?0:entry->second.duration;
}
const char* ExternalLyrics::Apply(dynamic_island::Media& media) {
    auto& s = *impl_;
    const auto now = GetTickCount64();
    media.lyrics.reset();
    if (!media.available || !std::isfinite(media.position) || media.position<0 ||
        !std::isfinite(media.duration) || media.duration<0 || media.duration>86400 || media.position>86400 ||
        Normal(media.title).empty()||(ypm::CatalogId(media.neteaseSongId).empty()&&
        (media.artist.empty()?media.duration<=1:Artists(media.artist).empty()))) { Clear(); return "waiting"; }
    // Do not submit local paths, URLs or unusual control strings as metadata.
    for(const auto* field:{&media.title,&media.artist}){
        if(field->empty())continue;
        if(field->size()>220||field->find_first_of(L"\\\r\n")!=field->npos||field->find(L"://")!=field->npos||
           field->front()==L'/'||std::any_of(field->begin(),field->end(),[](wchar_t c){return c<32;})){
            Clear();return "waiting";
        }
    }
    const auto key = media.app + "\n" + media.id + "\n" + media.neteaseSongId + "\n" + text::Utf8(media.title) + "\n" +
                     text::Utf8(media.artist) + "\n" + std::to_string(std::lround(media.duration));
    std::lock_guard guard(s.mutex);
    if (key != s.key) {
        ++s.generation;++s.coverGeneration;s.pending.reset();
        s.key = key;
        s.requested = false;
    }

    dynamic_island::LyricCues cues;
    {
        if(s.coverBusy&&(!media.playing||!media.artwork.empty()))++s.coverGeneration;
        const auto found = s.cache.find(key);
        const bool retry = found != s.cache.end() && found->second.failed &&
                           now>=found->second.at && now-found->second.at>=60000;
        if (found != s.cache.end() && !retry) {
            if(media.artwork.empty()){
                if(!found->second.artwork.empty())media.artwork=found->second.artwork;
                else if(media.playing)s.QueueCover(impl_,found->second.thumbnail);
            }
            cues = found->second.cues;
            if(!cues)return found->second.failed?"offline":"nomatch";
        }
        else if ((!s.requested || retry)&&media.playing) {
            if (!worker_.joinable()) {
                try {
                    worker_ = std::thread([state = impl_] {
                        state->Run();
                        std::lock_guard finished(state->mutex);
                        state->done = true;
                        state->wake.notify_all();
                    });
                } catch (...) { return "offline"; }
            }
            s.requested = true;
            if(retry){
                s.cache.erase(found);
                s.order.erase(std::remove(s.order.begin(),s.order.end(),key),s.order.end());
            }
            s.pending = Request{key, media.title, media.artist, media.duration, ++s.generation, media.neteaseSongId};
            s.wake.notify_all();
        }
        else if(!media.playing&&s.requested){
            ++s.generation;
            s.requested=false;
            s.pending.reset();
        }
    }
    if (!cues) return s.requested?"searching":"waiting";
    if(!media.positionKnown)return "timing";
    media.lyrics = std::move(cues);
    return "online";
}

}  // namespace lume::shell
