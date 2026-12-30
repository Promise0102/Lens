// Private test copy exposes Impl to this TU only. No real window or live
// receiver is started. Every preference, reminder and message is fabricated.
#include "apps/shell/dynamic_island_session.cpp"
#include <map>
#include <stdexcept>
#include <iostream>
using namespace lume;
using namespace lume::shell;
using namespace lume::platform::windows;
using Json=nlohmann::json;
namespace {
struct Memory final:settings::IFileStore {
    std::map<std::string,std::string> files;
    std::string writes;
    bool Read(const std::string& path,std::string& value)const override{
        auto it=files.find(path);if(it==files.end())return false;
        value=it->second;return true;
    }
    bool Exists(const std::string& path)const override{return files.count(path)!=0;}
    bool Write(const std::string& path,const std::string& value)override{
        writes+=value;
        files[path]=value;return true;
    }
    bool Rename(const std::string& from,const std::string& to)override{
        if(!Exists(from))return false;
        files[to]=files.at(from);files.erase(from);return true;
    }
    bool Remove(const std::string& path)override{files.erase(path);return true;}
};
void Check(bool result,const char* label){if(!result)throw std::runtime_error(label);}
}
int main(){
    try{
        Memory files;
        const std::string file="mock-reminder-history.json";
        files.files[file]=R"({"version":1,"entries":[{"kind":"wechat","title":"OLD-SENDER","body":"OLD-TEXT","displayedAt":1750000000},{"kind":"qq","title":"","body":"","displayedAt":1750000001},{"kind":"todo","title":"Sample todo","body":"14:00","taskId":"mock-todo","displayedAt":1750000002}]})";
        DynamicIslandSessionOptions config;
        config.preferencesPath="mock.json";
        config.monitors=[](){return std::vector<IslandMonitor>{};};
        config.notificationAllowed=[](){return false;};
        config.notificationContext=[](){return IslandReminderTick{};};
        config.monotonicMillis=[](){return std::uint64_t(1);};
        using Session=DynamicIslandSession::Impl;
        {
            Session session(GetModuleHandleW(nullptr),config,&files);
            auto prior=session.reminderHistoryView;
            Check(prior->size()==3&&prior->at(0).source==L"微信"&&prior->at(1).source==L"QQ","source labels");
            Check(prior->at(0).title==L"收到一条新消息"&&prior->at(1).body==L"上次会话的正文未保留","old placeholders");
            Check(files.files[file].find("OLD-")==std::string::npos,"legacy redaction");
            session.qqSource=session.wechatSource=session.previewSource=true;
            ReceivedIslandNotification note{"wechat","x",L"微信提醒",L"TEST-MESSAGE"};
            FormatIncoming(note,true,false);
            Check(note.title==L"收到一条新消息"&&note.body==L"TEST-MESSAGE","generic heading");
            note.title=note.body;FormatIncoming(note,true,false);
            Check(note.title!=note.body,"nonduplicated heading");
            FormatIncoming(note,false,false);
            Check(note.title==L"收到一条新消息"&&note.body==L"已关闭消息预览","preview disabled");
            note={"qq","y",L"QQ",{}};
            FormatIncoming(note,true,false);Check(note.body==L"应用未提供消息正文","body omitted");
            std::wstring title=L"TEST-TITLE"+std::wstring(270,L'文');
            std::wstring body=L"TEST-BODY\n"+std::wstring(8300,L'字');
            auto callback=session.RecordWhenShown("wechat",title,body,"SENSITIVE");
            auto mirror=callback;callback();mirror();
            Check(session.reminderHistory.size()==4,"mirrors only count once");
            const auto& head=session.reminderHistoryView->front();
            Check(head.title.size()==256&&head.body.size()==8192&&head.body[9]==L'\n',"full volatile limit");
            session.RecordWhenShown("qq",L"TEST-QQ",L"TEST-QQ-TEXT")();
            auto later=session.RecordWhenShown("wechat",L"TEST-STALE",L"TEST-STALE-BODY");
            session.QueueNotification({"a",L"TEST-A",L"TEST-TEXT-A",{},"qq","qq"});
            session.QueueNotification({"b",L"TEST-B",L"TEST-TEXT-B",{},"qq","qq"});
            session.QueueNotification({"c",L"TEST-C",L"TEST-TEXT-C",{},"wechat","wechat"});
            session.QueueNotification({"d",L"Weather",L"Sample",{},"rain"});
            Check(session.pendingNotifications.size()==4,"preserve different same-source messages");
            session.ForgetMessages(false,true);
            Check(session.pendingNotifications.size()==3&&session.pendingNotifications.back().notice.icon=="rain","prune only affected queue");
            Check(session.reminderHistoryView->at(0).title==L"TEST-QQ"&&session.reminderHistoryView->at(1).body==L"已关闭消息预览","prune only affected history");
            later();Check(session.reminderHistory.size()==5,"stale callback");
            const auto persisted=Json::parse(files.files[file]).at("entries");
            Check(persisted.at(0).at("title")=="收到一条新消息"&&persisted.at(0).at("body")==""&&persisted.at(0).size()==4,"safe storage shape");
            Check(persisted.back().at("taskId")=="mock-todo"&&persisted.back().at("title")=="Sample todo","non-chat data kept");
            session.RecordWhenShown("wechat",L"TEST-NAME",L"TEST-INITIAL",{},"SENSITIVE-ID")();
            const auto keepId=session.reminderHistoryView->front().id;
            const auto size=session.reminderHistoryView->size();
            const auto bytes=files.writes.size();
            auto update=session.RecordWhenShown("wechat",L"TEST-NAME",L"TEST-REVISED",{},"SENSITIVE-ID");
            auto peer=update;update();peer();
            Check(session.reminderHistoryView->size()==size&&session.reminderHistoryView->front().id==keepId&&
                  session.reminderHistoryView->front().body==L"TEST-REVISED"&&files.writes.size()==bytes,
                  "in-place text update without replay or disk write");
            session.RecordWhenShown("qq",L"TEST-OTHER",L"TEST-DISTINCT",{},"SENSITIVE-ID")();
            Check(session.reminderHistoryView->size()==size+1,"source IDs scoped by messenger");
            auto stale=session.RecordWhenShown("wechat",L"TEST-OLD",L"TEST-STALE",{},"SENSITIVE-ID");
            NotificationReceiverState runtime;
            runtime.qq="attention";runtime.wechat="listening";runtime.summaryAvailable=true;
            session.SyncMessagePrivacy(runtime,false);
            runtime.summaryAvailable=false;runtime.contentEpoch=1;
            session.SyncMessagePrivacy(runtime,false);
            stale();
            Check(session.reminderHistoryView->size()==size+1&&session.reminderHistoryView->at(0).body==L"已关闭消息预览"&&
                  session.reminderHistoryView->at(1).body==L"已关闭消息预览"&&
                  session.reminderHistory.front().messageKey.empty(),"permission loss removes all message data even with taskbar fallback");
            session.RecordWhenShown("qq",L"TEST-NAME",L"TEST-LOCK",{},"SENSITIVE-LOCK")();
            session.SyncMessagePrivacy(runtime,true);
            Check(session.reminderHistoryView->front().body==L"已关闭消息预览","screen lock clears retained text");
            session.SyncMessagePrivacy(runtime,false);
            Check(session.reminderHistoryView->front().body==L"已关闭消息预览","no restored plaintext after unlock");
            for(int i=0;i<28;++i)session.RecordWhenShown("qq",L"TEST-NEW",L"TEST-RECENT")();
            Check(session.reminderHistoryView->size()==20&&Json::parse(files.files[file]).at("entries").size()==20,"capacity");
            Check(files.writes.find("TEST-")==std::string::npos&&files.writes.find("SENSITIVE")==std::string::npos,"no body, sender or task identity written");
            session.Shutdown();Check(!session.reminderHistoryView&&session.reminderHistory.empty()&&session.pendingNotifications.empty(),"shutdown");
        }
        {
            Session reopened(GetModuleHandleW(nullptr),config,&files);
            for(const auto& row:*reopened.reminderHistoryView)
                Check(row.source==L"QQ"&&row.title==L"收到一条新消息"&&row.body==L"上次会话的正文未保留","redacted on restart");
            reopened.Shutdown();
        }
        std::cout<<"PASS: volatile QQ/WeChat text, new and old placeholders, 20-entry limit, safe serialization, per-source removal, burst queue, mirrored display, restart, shutdown.\n";
    }catch(const std::exception& e){std::cerr<<e.what()<<'\n';return 2;}
}
