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
            Check(prior->size()==1&&prior->front().icon=="todo","previous-session chat placeholders removed");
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
            Check(session.reminderHistory.size()==2,"mirrors only count once");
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
            later();Check(session.reminderHistory.size()==3,"stale callback");
            const auto persisted=Json::parse(files.files[file]).at("entries");
            Check(persisted.size()==1&&persisted.at(0).at("kind")=="todo","no message stubs on disk");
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
            session.aiSource=session.taskSource=true;
            session.ReceiveMessage({"ai","codex-local:test",L"Codex",L"任务已完成"});
            Check(session.reminderHistoryView->front().source==L"AI 消息"&&session.reminderHistoryView->front().body==L"任务已完成",
                  "local Codex task in inbox before popup is shown");
            session.ReceiveMessage({"ai","SENSITIVE-WINDOWS",L"Claude",L"TEST-AI"});
            Check(session.pendingNotifications.back().notice.icon=="ai"&&!session.pendingNotifications.back().notice.activate&&
                  session.reminderHistoryView->front().body==L"TEST-AI","system AI popup with no implicit launch");
            Check(files.writes.find("Codex")==std::string::npos&&files.writes.find("Claude")==std::string::npos,"AI redaction");
            session.ForgetMessages(false,false,true);
            Check(session.reminderHistoryView->front().body==L"已关闭消息预览","AI opt-out clears messages");
            session.SyncMessagePrivacy(runtime,true);
            const auto lockedCount=session.reminderHistory.size();
            session.ReceiveMessage({"qq","SENSITIVE-LOCKED",L"TEST",L"TEST-LOCKED"});
            Check(session.reminderHistory.size()==lockedCount,"lock excludes pending private data");
            session.SyncMessagePrivacy(runtime,false);
            session.ReceiveMessage({"wechat","wechat:attention:42",{},{}});
            const auto beforeText=session.reminderHistoryView->size();
            const auto notice=session.reminderHistoryView->front().id;
            session.ReceiveMessage({"wechat","wechat:attention:42",L"群聊",L"小林：[图片]\n第二行"});
            Check(session.reminderHistoryView->size()==beforeText&&session.reminderHistoryView->front().id==notice&&
                  session.reminderHistoryView->front().title==L"群聊"&&session.reminderHistoryView->front().body==L"小林：[图片]\n第二行"&&
                  session.pendingNotifications.back().notice.body==L"小林：[图片]\n第二行",
                  "late WeChat text replaces an empty shell alert in both the inbox and the pending popup");
            const auto setLimit=[&](std::wstring_view key,int limit){
                auto reply=session.HandleNotifications(std::wstring(LR"({"scope":"island-notifications","version":1,"action":"set","key":")")+
                    std::wstring(key)+LR"(","value":)"+std::to_wstring(limit)+L"}");
                return reply&&Json::parse(*reply).value("saved",false);
            };
            const auto count=[&](std::string_view kind){
                return std::count_if(session.reminderHistory.begin(),session.reminderHistory.end(),[&](const auto& r){return r.kind==kind;});
            };
            Check(session.MessageLimits()==std::array<int,3>{5,5,5},"default 5 per channel");
            Check(setLimit(L"historyQQLimit",15),"set QQ limit");
            for(int i=0;i<12;++i)session.ReceiveMessage({"qq","seq"+std::to_string(i),L"TEST",L"TEST-"+std::to_wstring(i)});
            Check(session.reminderHistoryView->at(11).body==L"TEST-0"&&session.reminderHistoryView->front().body==L"TEST-11",
                  "a burst longer than the popup lifetime is complete in the inbox");
            for(int i=0;i<28;++i)session.RecordWhenShown("qq",L"TEST-NEW",L"TEST-RECENT")();
            Check(count("qq")==15&&count("todo")==1&&count("wechat")>0&&count("ai")>0,"QQ cap independent");
            for(int i=0;i<8;++i){
                session.ReceiveMessage({"wechat","w"+std::to_string(i),L"同一会话",L"TEST-W"+std::to_wstring(i),L"w:2"});
                session.ReceiveMessage({"ai","a"+std::to_string(i),L"Codex",L"TEST-A"+std::to_wstring(i),L"opaque",L"Codex"});
            }
            Check(count("wechat")==5&&count("ai")==5&&session.reminderHistoryView->size()==26,"unlimited All union");
            Check(session.reminderHistoryView->front().conversation==L"opaque"&&session.reminderHistoryView->front().app==L"Codex","conversation metadata");
            Check(setLimit(L"historyWeChatLimit",1)&&count("wechat")==1&&count("qq")==15&&count("ai")==5,"shrink one source");
            Check(session.reminderHistoryView->at(1).body==L"TEST-W7","retains latest");
            Check(setLimit(L"historyAILimit",3)&&setLimit(L"historyQQLimit",4)&&session.reminderHistory.size()==9,"independent caps");
            Check(Json::parse(files.files[file]).at("entries").size()==1,"only non-message persisted");
            Check(files.writes.find("TEST-")==std::string::npos&&files.writes.find("SENSITIVE")==std::string::npos,"no body, sender or task identity written");
            session.Shutdown();Check(!session.reminderHistoryView&&session.reminderHistory.empty()&&session.pendingNotifications.empty(),"shutdown");
        }
        {
            Session reopened(GetModuleHandleW(nullptr),config,&files);
            Check(reopened.reminderHistoryView->size()==1&&reopened.reminderHistoryView->front().icon=="todo","chats cleared on exit");
            Check(reopened.MessageLimits()==std::array<int,3>{1,4,3},"persist limits, never message metadata");
            reopened.Shutdown();
        }
        std::cout<<"PASS: volatile QQ/WeChat text, placeholder migration, independent 1-15 caps, uncapped union, safe serialization, per-source removal, burst queue, mirrored display, restart, shutdown.\n";
    }catch(const std::exception& e){std::cerr<<e.what()<<'\n';return 2;}
}
