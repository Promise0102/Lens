// All sources, captions and flags below are fabricated. No notification
// listener, UIA object, worker, handle, clipboard or user profile is opened.
#include "platform/windows/dynamic_island/notification_receiver.cpp"
#include <cstdio>
#include <cassert>
namespace lume::platform::windows::diag {
void Log(std::string_view,std::string_view){}
}
int main(){
    using namespace lume::platform::windows;
    NotificationReceiverOptions all{true,true,true,true};
    NotificationReceiverOptions qq{true,true,false,true};
    NotificationReceiverOptions wechat{true,false,true,true};
    const auto check=[&](const wchar_t* id,const char* expected){
        assert(popup::Source(all,id)==expected);
    };
    check(L"QQ","qq");check(L"WeChat","wechat");check(L"Tencent.Weixin","wechat");
    check(L"D:\\Fake\\WeChat.exe","wechat");check(L"D:\\Fake\\Weixin.exe","wechat");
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
    assert(!popup::PopupClass(L"WeChatMainWndForPC")&&!popup::PopupClass(L"Chrome_WidgetWin_1"));
    assert(popup::PopupClass(L"WeChatNotifyWnd"));
    assert(!popup::Geometry(1024,800,96,WS_POPUP,WS_EX_TOPMOST|WS_EX_TOOLWINDOW));
    assert(!popup::Geometry(400,180,96,WS_POPUP,WS_EX_TOPMOST|WS_EX_APPWINDOW));
    assert(popup::Geometry(420,140,96,WS_POPUP,WS_EX_TOPMOST|WS_EX_TOOLWINDOW));
    ReceivedIslandNotification item;
    popup::Content combined;combined.Add(L"  模拟群组 ",true);combined.Add(L"模拟发送人",false);
    combined.Add(L"示例正文\r\n第二行",false);combined.Add(L"示例正文\r\n第二行",false);
    combined.Add(L"附加内容",false);combined.Publish(item);
    assert(item.title==L"模拟群组"&&item.body==L"模拟发送人\n示例正文\n第二行\n附加内容");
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
    assert(!popup::SummaryAllowed(all,true,false,true));
    assert(popup::SummaryAllowed(enabled,true,false,true));
    assert(!popup::SummaryAllowed(enabled,false,false,true));
    assert(!popup::SummaryAllowed(enabled,true,true,true));
    assert(!popup::SummaryAllowed(enabled,true,false,false));
    assert(!popup::SummaryAllowed({true,true,true,false,true},true,false,true));
    assert(!popup::SummaryAllowed({true,true,false,true,true},true,false,true));
    assert(!popup::SummaryAllowed({false,true,true,true,true},true,false,true));
    assert(!popup::LocalWeChatPath(L"wechat.exe"));
    assert(!popup::LocalWeChatPath(L"D:\\Folder\\..\\WeChat.exe"));
    assert(!popup::LocalWeChatPath(L"\\\\share\\Weixin.exe"));
    assert(!popup::LocalWeChatPath(L"C:\\Fake\\QQ.exe"));
    assert(!popup::LocalWeChatPath(L"C:\\Fake\\WeChat.exe:stream"));
    assert(popup::LocalWeChatPath(L"D:\\Synthetic\\Weixin.exe"));
    const auto summary=[](const wchar_t* id,const wchar_t* caption){
        return popup::ParseRow(id,caption,L"09:15");
    };
    assert(!summary(L"chat_input",L"示例群\n[1条]测试"));
    assert(!summary(L"session_item_",L"示例群\n[1条]测试"));
    assert(!summary(L"session_item_其他群",L"示例群\n[1条]测试"));
    assert(!summary(L"session_item_折叠的群聊",L"折叠的群聊\n[2条]测试"));
    const auto first=summary(L"session_item_示例群",L"示例群\n已置顶\n[1条]演示人：测试一\n09:14");
    const auto second=summary(L"session_item_示例群",L"示例群\n[2条]演示人：测试二\n09:15");
    const auto third=summary(L"session_item_示例群",L"示例群\n[2条]仅更新可见文本\n09:15");
    const auto fourth=summary(L"session_item_示例群",L"示例群\n消息免打扰\n[3条]静音测试\n09:15");
    const auto mention=summary(L"session_item_示例群",L"示例群\n[有人@我][4条]演示人：请确认\n9:15");
    const auto other=summary(L"session_item_模拟组",L"模拟组\n[1条]新项目\n09:15");
    const auto stale=summary(L"session_item_存档组",L"存档组\n[1条]非当前消息\n09:00");
    const auto noCount=summary(L"session_item_示例群",L"示例群\n无未读标记的可见摘要\n09:15");
    assert(first&&second&&third&&fourth&&mention&&other&&stale&&noCount);
    assert(!first->fresh&&first->unread==1&&first->body==L"演示人：测试一");
    assert(second->fresh&&second->unread==2&&second->body==L"演示人：测试二");
    assert(fourth->muted&&mention->fresh&&mention->unread==4&&mention->body==L"[有人@我] 演示人：请确认");
    assert(!noCount->unread&&noCount->body.empty());
    popup::TopRowBaseline baseline;
    assert(!baseline.Observe(*first,18,true));  // first snapshot never delivered
    assert(!baseline.Observe(*first,18,true));
    assert(baseline.Observe(*second,18,false));
    assert(!baseline.Observe(*third,18,true)); // body change alone is not new unread
    assert(!baseline.Observe(*fourth,18,true));
    assert(baseline.Observe(*mention,18,true));
    assert(!baseline.Observe(*stale,18,true));
    assert(baseline.Observe(*other,18,true));
    assert(!baseline.Observe(*second,19,true)); // process changed
    assert(!baseline.Observe(*other,19,false)); // no attention for another top conversation
    baseline={};assert(!baseline.Observe(*mention,19,true)); // lock/reconfigure resets baseline
    const auto cap=summary(L"session_item_示例群",L"示例群\n[99+条]模拟满额一\n09:15");
    const auto cap2=summary(L"session_item_示例群",L"示例群\n[99+条]模拟满额二\n09:15");
    assert(cap&&cap2&&baseline.Observe(*cap,19,false)&&baseline.Observe(*cap2,19,false));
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
    std::puts("PASS: access gates, locked/denied states, WeChat top-row baseline, counts, process reset, QQ groups, popup refresh, cross-source dedup. Synthetic values only.");

}
