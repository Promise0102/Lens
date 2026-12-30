#include "apps/shell/external_lyrics.h"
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
    for (std::size_t i = 0; i < lines.size(); ++i) {
        const auto& line = lines[i];
        const double next = i + 1 < lines.size() ? lines[i + 1].startTime : line.startTime + 8;
        dynamic_island::LyricCue cue{line.startTime, line.endTime > line.startTime ? line.endTime : next, text::Wide(line.fullText)};
        cue.words.reserve(line.words.size());
        for(const auto& word:line.words)
            cue.words.push_back({word.startTime,word.endTime,text::Wide(word.text)});
        cues->push_back(std::move(cue));
    }
    return cues;
}

namespace {
using music::auth::Json;
using music::auth::Provider;

// Ignore typography, but keep version remarks: live, accompaniment and studio
// recordings have different timing even when the song and singer are the same.
std::wstring Normal(std::wstring_view value) {
    std::wstring result;
    for (const wchar_t c : value) {
        if (std::iswspace(c) || std::iswpunct(c) || c == L'·' || c == L'・' || c == L'、' ||
            c == L'（' || c == L'）' || c == L'【' || c == L'】' || c == L'《' || c == L'》') continue;
        result.push_back(static_cast<wchar_t>(std::towlower(c)));
    }
    return result;
}
bool Separator(wchar_t c) {
    return c==L'/'||c==L'／'||c==L','||c==L'，'||c==L'、'||c==L'&'||c==L'＆'||c==L';'||c==L'；';
}
std::wstring SearchArtists(std::wstring_view value) {
    std::wstring result;
    bool space=false;
    for(const auto ch:value){
        if(Separator(ch)||std::iswspace(ch)){space=!result.empty();continue;}
        if(space)result.push_back(L' ');
        result.push_back(ch);space=false;
    }
    return result;
}
std::vector<std::wstring> Artists(std::wstring_view value) {
    std::vector<std::wstring> result;
    std::wstring part;
    std::wstring all(value);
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

struct Request { std::string key; std::wstring title, artist; double duration = 0; std::uint64_t generation = 0; };

// Require the recording's title and a named artist. Do not fall back to a
// different singer when the requested recording is absent from a catalogue.
struct Candidate { std::string id; double length = 0, score = 0; std::string artwork; };
std::optional<Candidate> Match(const Json& page, const Request& request) {
    if (!page.is_object() || !page.contains("tracks") || !page["tracks"].is_array()) return {};
    const auto title = Normal(request.title);
    const auto artists = Artists(request.artist);
    if(title.empty()||artists.empty())return {};
    std::optional<Candidate> best;
    for (const auto& item : page["tracks"]) {
        if (!item.is_object() || !item.contains("id") || !item["id"].is_string() || !item.contains("title") ||
            !item["title"].is_string()||!item.contains("artist")||!item["artist"].is_string()||
            ypm::CatalogId(item["id"].get_ref<const std::string&>()).empty()) continue;
        const auto raw = text::Wide(item["title"].get<std::string>());
        if (Normal(raw) != title) continue;
        // "A / B" (player) and "B, A" (catalog) are equivalent. A alone or
        // A with an unrelated collaborator must not select another recording.
        if(Artists(text::Wide(item["artist"].get_ref<const std::string&>()))!=artists)continue;
        double score = 0;
        if (raw.find_first_of(L"(（[【") != raw.npos && request.title.find_first_of(L"(（[【") == std::wstring::npos) score += 20;
        if(item.contains("duration")&&!item["duration"].is_number())continue;
        const double length = item.value("duration", 0.0);
        if(!std::isfinite(length)||length<0||length>86400)continue;
        if(request.duration>1&&length<=1)score+=9;
        if (request.duration > 1 && length > 1) {
            const double gap = std::abs(length - request.duration);
            if (gap > 8) continue;
            score += gap;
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
    if(!exchange||cancelled()||request.artist.empty())return {};
    const auto query=text::Utf8(request.title+L" "+SearchArtists(request.artist));
    if(query.empty()||query.size()>512)return {};
    const auto page=music::online::Execute(Provider::Netease,"search",{{"query",query},{"limit",10}},nullptr,cancelled,exchange);
    const auto match=Match(page,request);
    if(!match||cancelled())return {};
    if(selected)*selected=*match;
    const auto payload=ypm::RequestLyrics(match->id,cancelled,exchange);
    if(cancelled())return {};
    return ypm::Parse(payload,match->length>0?match->length:request.duration).lines;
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

    std::vector<music::LyricLine> Find(const Request& request,Candidate& selected) {
        const auto cancelled = [this, g = request.generation] { return stop || generation.load() != g; };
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

void ExternalLyrics::Clear() {
    auto& s = *impl_;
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
        Normal(media.title).empty()||Artists(media.artist).empty()) { Clear(); return "waiting"; }
    // Do not submit local paths, URLs or unusual control strings as metadata.
    for(const auto* field:{&media.title,&media.artist})
        if(field->size()>220||field->find_first_of(L"\\\r\n")!=field->npos||field->find(L"://")!=field->npos||
           field->front()==L'/'||std::any_of(field->begin(),field->end(),[](wchar_t c){return c<32;})){
            Clear();return "waiting";
        }
    const auto key = media.app + "\n" + media.id + "\n" + text::Utf8(media.title) + "\n" +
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
            s.pending = Request{key, media.title, media.artist, media.duration, ++s.generation};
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
