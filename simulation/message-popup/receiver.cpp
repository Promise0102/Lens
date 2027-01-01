// All sources, captions and flags below are fabricated. No notification
// listener, UIA object, worker, handle, clipboard or user profile is opened.
#include "platform/windows/dynamic_island/notification_receiver.cpp"
#include <cstdio>
#include <cassert>
namespace lume::platform::windows::diag {
void Log(std::string_view,std::string_view){}
}
int main(int argc,char** argv){
    using namespace lume::platform::windows;
    if(argc>1&&(std::string_view(argv[1])=="--brim"||std::string_view(argv[1])=="--brim-native")){
        const auto native=InvokeBrim({{"op","toast"},{"appId","Weixin"},{"lines",{"群","乙: [Photo]","第二行"}}});
        assert(native.at("source")=="wechat"&&native.at("title")=="群"&&native.at("body")=="乙: [图片]\n第二行");
        assert(InvokeBrim({{"op","toast"},{"appId","Chrome"},{"lines",{"QQ","Codex"}}}).empty());
        const auto log=InvokeBrim({{"op","toastTest"}});
        assert(log.value("reconcile",false)&&log.at("items").size()==2);
        assert(log.at("items").at(0).at("id")==12&&log.at("items").at(1).at("app")=="QQ");
        assert(!GetModuleHandleW(L"hostfxr.dll")&&!GetModuleHandleW(L"coreclr.dll"));
        std::puts("PASS: synthetic event batch, toast identity and media labels in Rust alone");
        assert(InvokeBrim({{"op","chatTest"}}).value("ok",false));
        popup::Content media;
        media.Add(L"测试群",true);media.Add(L"小林：[Photo]",false);media.Add(L"第二行",false);
        ReceivedIslandNotification message{"wechat","w",{},{}};
        media.PublishToast(message,L"Weixin",L"微信");
        assert(message.title==L"测试群"&&message.body==L"小林：[图片]\n第二行");
        assert(!GetModuleHandleW(L"hostfxr.dll")&&!GetModuleHandleW(L"coreclr.dll"));
        std::puts("PASS: Rust snapshot changes and multiline media placeholder without .NET");
    }
    NotificationReceiverOptions all{true,true,true,true};
    NotificationReceiverOptions qq{true,true,false,true};
    NotificationReceiverOptions wechat{true,false,true,true};
    NotificationReceiverOptions ai{true,false,false,true,false,true};
    assert(Listening(ai)&&popup::Selected(ai,"ai")&&!popup::Selected(ai,"qq"));
    assert(!Same(ai,{true,false,false,true}));
    assert(!Listening({true,false,false,true}));
    assert(popup::Preview(ai,false,true)&&!popup::Preview(ai,true,true)&&!popup::Preview(ai,false,false));
    assert(!popup::SummaryAllowed(ai,true));
    assert(!popup::HeaderOnly(ai,false,false));
    const NotificationReceiverOptions noText{true,false,false,false,false,true};
    assert(!popup::Preview(noText,false,true)&&popup::HeaderOnly(noText,false,false));
    assert(!popup::HeaderOnly(noText,true,false)&&!popup::HeaderOnly(noText,false,true));
    assert(!popup::HeaderOnly({false,false,false,false,false,true},false,false));
    assert(popup::HeaderOnly({true,true,true,false},false,false));
    assert(!popup::HeaderOnly({true,true,true,false},true,false));
    assert(!popup::HeaderOnly({true,false,false,false},false,false));
    assert(!popup::Selected(all,"ai")&&popup::Source(all,L"OpenAI.Codex_2p2nqsd0c76g0!App").empty());
    for(auto id:{L"OpenAI.Codex_2p2nqsd0c76g0!App",L"OpenAI.ChatGPT-Desktop_2p2nqsd0c76g0!ChatGPT",
                 L"Claude_pzs8sxrjxfjjc!Claude",L"com.squirrel.claude.Claude",L"Anysphere.Cursor",
                 L"com.google.gemini.windows",L"OpenAI.ChatGPT"})assert(popup::Source(ai,id)=="ai");
    for(auto id:{L"QQ",L"WeChat",L"Chrome",L"Codex.exe",L"NotClaude",L"ChatGPT Music",L"ChatGPT.",
                 L"OpenAI.Codex_bad!App",L"Claude_pzs8sxrjxfjjc!https://example.com",L"Anysphere.Cursor.Agent",
                 L"OpenAI.Codex_2p2nqsd0c76g0!",L"OpenAI.Codex_2p2nqsd0c76g0!App!App"})
        assert(popup::Source(ai,id).empty());
    ReceivedIslandNotification task{"ai","a1",L"任务完成",L"状态：完成\n第二行\n第三行"};
    popup::LabelAi(task,popup::AiName(L"OpenAI.Codex_2p2nqsd0c76g0!App"));popup::Normalize(task);
    assert(task.title==L"Codex · 任务完成"&&task.body==L"状态：完成\n第二行\n第三行");
    task.title.clear();popup::LabelAi(task,L"Claude");
    assert(task.title==L"Claude");
    task.title=std::wstring(256,L'A');task.body=L"详情";
    popup::LabelAi(task,L"ChatGPT");
    assert(task.title==L"ChatGPT"&&task.body==std::wstring(256,L'A')+L"\n详情");
    task.title.clear();task.body.clear();popup::LabelAi(task,L"Cursor");
    assert(task.title.empty()&&task.body.empty());
    const auto check=[&](const wchar_t* id,const char* expected){
        assert(popup::Source(all,id)==expected);
    };
    check(L"QQ","qq");check(L"WeChat","wechat");check(L"Tencent.Weixin","wechat");
    check(L"D:\\Fake\\WeChat.exe","wechat");check(L"D:\\Fake\\Weixin.exe","wechat");
    check(L"D:\\Fake\\QQNT\\QQ.exe","qq");check(L"D:\\Fake\\qq.EXE","qq");
    for(auto id:{L"\\\\drive\\QQ.exe",L"D:\\Fake\\..\\QQ.exe",L"D:\\Fake\\QQ.exe -x",
                 L"D:\\Fake\\QQMusic.exe",L"D:\\Fake\\foo.exe:QQ.exe"})check(id,"");
    assert(!MatchesInstalledNotificationApp("qq",L"D:\\Fake\\QQ.exe",L"D:\\Other\\QQ.exe"));
    check(L"TencentWeChatLimited.WeChatUWP_sdtnhv12zgd7a!App","wechat");
    for(auto id:{L"QQMusic",L"NotQQ",L"wechat.exe",L"WeChatWork",L"QQ.exe",L"X.Weixin",
          L"D:\\Fake\\WeChat.exe -x",L"\\\\drive\\WeChat.exe",L"WeixinPay",L"QQ "})check(id,"");
    assert(popup::Source(qq,L"WeChat").empty());
    assert(popup::Source(wechat,L"QQ").empty());
    assert(popup::Source({},L"QQ").empty());
    assert(!popup::Preview(all,true,true));assert(!popup::Preview(all,false,false));
    assert(!popup::Preview({true,true,true,false},false,true));
    assert(!popup::Preview({false,true,true,true},false,true));
    assert(popup::Preview(qq,false,true)&&popup::Preview(wechat,false,true));
    assert(!popup::ShellToast(L"ActionCenter")&&!popup::ShellToast(L"NotificationCenter"));
    assert(popup::ShellToast(L"ToastView")&&popup::Header(L"AppName"));
    assert(popup::VisibleApp(L"QQ")=="qq"&&popup::VisibleApp(L"微信")=="wechat");
    assert(popup::VisibleApp(L"QQ音乐").empty()&&popup::VisibleApp(L"企业微信").empty());
    assert(popup::VisibleApp(L"ChatGPT")=="ai"&&popup::VisibleApp(L"Claude")=="ai");
    assert(popup::VisibleApp(L"Not Codex").empty()&&popup::VisibleApp(L"").empty());
    assert(popup::Header(L"AppNameText")&&popup::ShellClass(L"Windows.UI.Core.CoreWindow"));
    assert(popup::ShellToast(L"ToastNotificationView")&&popup::ShellToast(L"ToastContent"));
    assert(!popup::ShellToast(L"NotificationList")&&!popup::ShellToast(L"ToastHistory"));
    assert(popup::Center(L"ActionCenter")&&popup::Center(L"NotificationCenterView"));
    assert(!popup::Geometry(420,140,96,0,WS_EX_TOPMOST));
    assert(popup::ShellGeometry(420,140,96,0,WS_EX_TOPMOST));
    assert(!popup::ShellGeometry(420,140,96,WS_CHILD,WS_EX_TOPMOST));
    assert(!popup::ShellGeometry(420,140,96,0,WS_EX_APPWINDOW|WS_EX_TOPMOST));
    assert(!popup::ShellGeometry(1500,760,96,WS_POPUP,WS_EX_TOPMOST));
    assert(!popup::PopupClass(L"WeChatMainWndForPC")&&!popup::PopupClass(L"Chrome_WidgetWin_1"));
    assert(popup::PopupClass(L"WeChatNotifyWnd"));
    assert(!popup::Geometry(1024,800,96,WS_POPUP,WS_EX_TOPMOST|WS_EX_TOOLWINDOW));
    assert(!popup::Geometry(400,180,96,WS_POPUP,WS_EX_TOPMOST|WS_EX_APPWINDOW));
    assert(popup::Geometry(420,140,96,WS_POPUP,WS_EX_TOPMOST|WS_EX_TOOLWINDOW));
    ReceivedIslandNotification item;
    popup::Content combined;combined.Add(L"  模拟群组 ",true);combined.Add(L"模拟发送人",false);
    combined.Add(L"示例正文\r\n第二行",false);combined.Add(L"示例正文\r\n第二行",false,true);
    combined.Add(L"附加内容",false);combined.Publish(item);
    assert(item.title==L"模拟群组"&&item.body==L"模拟发送人\n示例正文\n第二行\n附加内容");
    popup::Content repeat;
    repeat.Add(L"测试人",true);repeat.Add(L"测试人",false);
    repeat.Add(L"确认",false);repeat.Add(L"确认",false);
    repeat.Add(L"甲\r乙",false);repeat.Publish(item);
    item.source="wechat";popup::Normalize(item);
    assert(item.title==L"测试人"&&item.body==L"测试人\n确认\n确认\n甲\n乙");
    popup::Content single;single.Add(L"单行正文",true);single.Publish(item);
    assert(item.title.empty()&&item.body==L"单行正文");
    popup::Content large;large.Add(std::wstring(256,L'标'),true);
    large.Add(std::wstring(9000,L'字'),false);large.Publish(item);
    assert(item.title.size()==256&&item.body.size()==8192);
    std::wstring wide(8191,L'A');wide+=L"\U0001F44B";
    assert(popup::Clean(wide,8192).size()==8191);
    QQNotificationDeduplicator seen;seen.Reset(50);
    assert(!seen.Accept(1,49)&&seen.Accept(1,50)&&!seen.Accept(1,50));
    assert(seen.Accept(1,51));seen.Reset(55);assert(!seen.CanAccept(1,51));
    // Pure values only: no window lookup or WinRT access requests.
    NotificationReceiverOptions enabled{true,true,true,true,true};
    assert(!Same(enabled,all));
    assert(popup::AccessRevoked(true,false,false,false));
    assert(popup::AccessRevoked(true,false,false,true));
    assert(popup::AccessRevoked(false,false,false,true));
    assert(!popup::AccessRevoked(false,true,false,true));
    assert(!popup::AccessRevoked(false,false,false,false));
    assert(!popup::AccessRevoked(false,false,true,false));
    assert(!popup::SummaryAllowed(all,true));
    assert(popup::SummaryAllowed(enabled,true));
    assert(!popup::SummaryAllowed(enabled,false));
    assert(!popup::SummaryAllowed({true,true,true,false,true},true));
    assert(!popup::SummaryAllowed({true,true,false,true,true},true));
    assert(!popup::SummaryAllowed({false,true,true,true,true},true));
    assert(!popup::LocalWeChatPath(L"wechat.exe"));
    assert(!popup::LocalWeChatPath(L"D:\\Folder\\..\\WeChat.exe"));
    assert(!popup::LocalWeChatPath(L"\\\\share\\Weixin.exe"));
    assert(!popup::LocalWeChatPath(L"C:\\Fake\\QQ.exe"));
    assert(!popup::LocalWeChatPath(L"C:\\Fake\\WeChat.exe:stream"));
    assert(popup::LocalWeChatPath(L"D:\\Synthetic\\Weixin.exe"));
    // The BrimDeck module owns row parsing and per-account baselines. Only
    // accept rows from the process whitelist supplied to that same read.
    auto result=popup::Json::parse(R"({"reading":true,"items":[
        {"pid":17,"title":"示例群","body":"未授权账户"},
        {"pid":18,"title":"演示甲","body":"第一行\n第二行"},
        {"pid":19,"title":"演示乙","body":"下一条"},
        {"pid":19,"title":"演示乙","body":"下一条"},
        {"pid":18,"title":"缺失文字"},{"pid":19,"body":"缺少会话"},
        {"pid":4294967314,"title":"溢出","body":"溢出"}]})");
    popup::WeChatLists windows;
    std::uint64_t key=0;
    assert(windows.Messages(result,key).empty());
    windows.allowed={18,19};
    const auto fresh=windows.Messages(result,key);
    assert(fresh.size()==3&&fresh[0].title==L"演示甲"&&fresh[0].body==L"第一行\n第二行");
    assert(fresh[1].source=="wechat"&&fresh[1].body==fresh[2].body&&fresh[1].id!=fresh[2].id);
    assert(windows.Messages({},key).empty());
    ReceivedIslandNotification preview{"wechat","t",L"模拟群",L"小林\n[图片]\n第二段"};
    popup::Normalize(preview);
    assert(preview.body==L"小林\n[图片]\n第二段");
    assert(!popup::Placeholder(preview));
    assert(popup::Placeholder({"wechat","flash",L"",L"收到一条新消息"}));
    assert(!popup::Placeholder({"wechat","flash",L"示例联系人",L"收到一条新消息"}));
    popup::Content lines;
    lines.Add(L"示例群",true);lines.Add(L"第一行",false);lines.Add(L"第二行",false);
    ReceivedIslandNotification parsed{"qq","q",{},{}};
    lines.PublishToast(parsed,L"QQ",L"QQ");
    assert(parsed.title==L"示例群"&&parsed.body.find(L"第一行")!=std::wstring::npos&&parsed.body.find(L"第二行")!=std::wstring::npos);
    ReceivedIslandNotification group{"qq","q1",L"测试群",L"模拟发送人\n一段假消息"};
    popup::Normalize(group);
    assert(group.title==L"测试群"&&group.body==L"模拟发送人：一段假消息");
    ReceivedIslandNotification singleLine{"wechat","w1",L"微信",L"示例人：展示用内容"};
    popup::Normalize(singleLine);assert(singleLine.title==L"示例人"&&singleLine.body==L"展示用内容");
    ReceivedIslandNotification time{"wechat","w2",L"",L"12:15 集合"};
    popup::Normalize(time);assert(time.title.empty()&&time.body==L"12:15 集合");
    ReceivedIslandNotification stable{"qq","q1",L"测试群",L"测试群：新的消息"};
    popup::Normalize(stable);assert(stable.title==L"测试群"&&stable.body==L"新的消息");
    const auto hash1=popup::Fingerprint(group),hash2=popup::Fingerprint(stable);
    assert(hash1&&hash2&&hash1!=hash2);
    seen.Reset(100);assert(seen.AcceptVersion(1,101,hash1)&&!seen.AcceptVersion(1,101,hash1));
    assert(seen.CanRefresh(1,101)&&seen.AcceptVersion(1,101,hash2)&&!seen.AcceptVersion(1,101,hash2));
    assert(!seen.AcceptVersion(1,101,0)&&!seen.AcceptVersion(1,98,hash1));
    seen.Reset(103);assert(!seen.CanRefresh(1,101));
    popup::Recent recent;
    assert(recent.Accept(hash1,popup::Origin::Popup,30));
    assert(!recent.Accept(hash1,popup::Origin::System,800));
    assert(!recent.Accept(hash1,popup::Origin::Summary,2000));
    assert(recent.Accept(hash1,popup::Origin::Popup,2020)); // distinct same-channel toast
    assert(recent.Accept(hash2,popup::Origin::System,2030));
    assert(recent.Accept(hash1,popup::Origin::Summary,6000));
    popup::Recent burst;
    assert(burst.Accept(hash1,popup::Origin::System,100));
    assert(!burst.Accept(hash1,popup::Origin::Popup,120));
    assert(burst.Accept(hash1,popup::Origin::Popup,160)); // another identical message
    assert(!burst.Accept(hash1,popup::Origin::System,180));
    assert(!burst.Accept(hash1,popup::Origin::Summary,200));
    assert(!burst.Accept(hash1,popup::Origin::Summary,240));
    assert(burst.Accept(hash1,popup::Origin::Summary,280));
    popup::BannerVersion version;
    std::uint64_t serial=0;
    assert(version.Update({"qq","",{},L"甲"},serial)&&version.state.label==1);
    assert(version.Update({"qq","",L"甲",L"第一行"},serial)&&version.state.label==1);
    assert(version.Update({"qq","",L"甲",L"第一行\n第二行"},serial)&&version.state.label==1);
    assert(!version.Update({"qq","",L"甲",L"第一行\n第二行"},serial));
    assert(version.Update({"qq","",L"乙",L"第一行\n第二行"},serial)&&version.state.label==2);
    assert(version.Update({"qq","",L"乙",L"下一条"},serial)&&version.state.label==3);
    assert(version.Update({"wechat","",L"乙",L"下一条"},serial)&&version.state.label==4);
    std::puts("PASS: AI application IDs and opt-in, locked/denied states, WeChat process boundaries and new rows, QQ groups, multiline text, banner revisions and per-occurrence dedup. Synthetic values only.");

}
