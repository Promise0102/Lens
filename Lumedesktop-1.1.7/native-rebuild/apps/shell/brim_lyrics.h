#pragma once
#include "core/music/music_lyrics.h"
#include "platform/windows/brim_bridge.h"
#include <algorithm>
#include <cmath>

namespace lume::shell {
// BrimDeck returns absolute millisecond marks. Bound the data at the renderer
// boundary. An inconsistent word span must not discard an entire song.
inline std::vector<music::LyricLine> BrimLines(const nlohmann::json& data,double duration) {
    const auto rows=data.find("lines");
    if(rows==data.end()||!rows->is_array()||rows->empty()||rows->size()>music::kLyricsMaxLines)return {};
    std::vector<music::LyricLine> result;
    result.reserve(rows->size());
    for(std::size_t i=0;i<rows->size();++i){
        const auto& row=(*rows)[i];
        music::LyricLine line;
        const double start=std::max(0.,row.at("ms").get<double>()/1000.);
        double end=i+1<rows->size()?(*rows)[i+1].at("ms").get<double>()/1000.:duration;
        if(end<=start)end=start+8.;
        line.startTime=start;line.endTime=end;
        line.fullText=row.at("text").get<std::string>();
        auto words=row.find("words");
        if(words!=row.end()&&words->is_array()&&words->size()<=music::kLyricsMaxWordsPerLine){
            std::string joined;
            double previous=start;
            for(const auto& part:*words){
                const double at=std::clamp(part.at("ms").get<double>()/1000.,previous,end);
                const double span=part.value("durationMs",0.)/1000.;
                if(!line.words.empty()&&line.words.back().endTime==previous)line.words.back().endTime=at;
                line.words.push_back({at,std::clamp(at+span,at,end),part.at("text").get<std::string>()});
                joined+=line.words.back().text;previous=at;
            }
            if(joined!=line.fullText)line.words.clear();
        }
        result.push_back(std::move(line));
    }
    if(!music::ValidateLyrics(result))return {};
    return result;
}
} // namespace lume::shell
