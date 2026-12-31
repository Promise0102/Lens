#include "core/dynamic_island/island_model.h"
#include <algorithm>
#include <cmath>
#include <utility>
namespace lume::dynamic_island {
std::vector<WordRange> TimedWordRanges(const LyricCue& cue,double lineEnd){
    if(cue.words.empty()||cue.words.size()>192||cue.text.empty()||cue.text.size()>768||
       !std::isfinite(cue.start)||!std::isfinite(lineEnd)||lineEnd<=cue.start)return {};
    const auto space=[](wchar_t ch){return ch==L' '||ch==L'\t'||ch==0x3000||ch==0xa0;};
    std::vector<WordRange> result;
    result.reserve(cue.words.size());
    std::size_t cursor=0;
    double last=cue.start;
    for(const auto& word:cue.words){
        if(!std::isfinite(word.start)||!std::isfinite(word.end)||word.start+.001<last||
           word.end<=word.start||word.end>lineEnd+.050||word.text.empty())return {};
        if(!space(word.text.front()))while(cursor<cue.text.size()&&space(cue.text[cursor]))++cursor;
        if(cue.text.compare(cursor,word.text.size(),word.text)!=0)return {};
        const auto end=cursor+word.text.size();
        if(end<cue.text.size()&&cue.text[end]>=0xdc00&&cue.text[end]<=0xdfff)return {};
        result.push_back({cursor,end});
        cursor=end;last=word.end;
    }
    while(cursor<cue.text.size()&&space(cue.text[cursor]))++cursor;
    if(cursor!=cue.text.size())return {};
    return result;
}
LyricLine CurrentLyric(const Media& media,double playhead,double previousStart) {
    if(!media.available)return {};
    if(!media.liveLyric.empty())return {media.liveLyric,media.liveLyricNext,0,0,true};
    if(!media.lyrics||!std::isfinite(playhead)||
       !(media.positionKnown||(media.app.empty()&&media.duration>0)))return {};
    const double position=playhead+std::clamp(media.lyricOffsetMs,-3000,3000)/1000.;
    // Adapted from BrimDeck.Core/Lyrics.cs LyricHold (Apache-2.0).
    // A coarse player report can land just before a line already on screen.
    const bool hold=media.playing&&playhead>0&&previousStart>=0&&
                    position<previousStart&&position>previousStart-LyricStepBack;
    const auto& cues=*media.lyrics;
    const auto next=std::upper_bound(cues.begin(),cues.end(),hold?previousStart:position,
        [](double t,const LyricCue& cue){return t<cue.start;});
    if(next==cues.begin())return {};
    const auto& cue=*(next-1);
    if(cue.text.empty()||!std::isfinite(cue.start)||!std::isfinite(cue.end))return {};
    const auto end=cue.end>cue.start?cue.end:next!=cues.end()?next->start:cue.start+8.;
    if(position>end+3.)return {};
    return {cue.text,next==cues.end()?std::wstring_view{}:std::wstring_view(next->text),cue.start,end,false,&cue};
}
bool Model::Update(Media media) {
    media.title.resize(std::min<std::size_t>(media.title.size(), 512));
    media.artist.resize(std::min<std::size_t>(media.artist.size(), 512));
    if (!media.available || media.id.empty() || media.id.size()>1024 || !media.session) media = {};
    if (!std::isfinite(media.duration) || media.duration < 0) media.duration = 0;
    media.duration = std::min(media.duration,604800.0);
    if (!std::isfinite(media.position)) media.position = 0;
    const bool measured = media.positionKnown || (media.app.empty() && media.duration > 0);
    media.position = std::clamp(media.position, 0.0, measured ? (media.duration > 0 ? media.duration : 604800.0) : 0.0);
    if (!measured) media.lyrics.reset();
    for(auto* line:{&media.liveLyric,&media.liveLyricNext}) {
        if(line->size()>512) {
            line->resize(512);
            if(line->back()>=0xd800&&line->back()<=0xdbff)line->pop_back();
        }
        for(auto& ch:*line)if(ch<0x20||ch==0x2028||ch==0x2029)ch=L' ';
        if(line->find_first_not_of(L" \u3000")==std::wstring::npos)line->clear();
    }
    if(media.liveLyric.empty())media.liveLyricNext.clear();
    media.lyricOffsetMs=std::clamp(media.lyricOffsetMs,-3000,3000);
    media.lyricFontSize=std::clamp(media.lyricFontSize,11,17);
    media.energy = std::isfinite(media.energy) ? std::clamp(media.energy, 0.0f, 1.0f) : 0.0f;
    for (auto& value : media.spectrum)
        value = std::isfinite(value) ? std::clamp(value, 0.0f, 1.0f) : 0.0f;
    // Compare in place after normalization. Avoid copying the previous cover
    // and skip the byte comparison altogether when a cheaper field changed.
    const auto& old=media_;
    const bool changed=old.session!=media.session||old.id!=media.id||old.playing!=media.playing||
        old.available!=media.available||old.duration!=media.duration||
        static_cast<std::uint64_t>(old.position)!=static_cast<std::uint64_t>(media.position)||
        old.title!=media.title||old.artist!=media.artist||old.energy!=media.energy||
        old.spectrum!=media.spectrum||LyricSettingsChanged(old,media)||old.artwork!=media.artwork;
    media_ = std::move(media);
    return changed;
}
void Model::StartFocus(std::uint64_t now) {
    deadline_ = now + 25ULL * 60 * 1000;
    remaining_ = 25 * 60;
    finished_ = false;
}
void Model::CancelFocus() { deadline_ = 0; remaining_ = 0; finished_ = false; }
bool Model::Tick(std::uint64_t now) {
    if (!deadline_) return false;
    const auto before = remaining_;
    if (now >= deadline_) { deadline_ = 0; remaining_ = 0; finished_ = true; }
    else remaining_ = static_cast<unsigned>((deadline_ - now + 999) / 1000);
    return before != remaining_;
}
}
