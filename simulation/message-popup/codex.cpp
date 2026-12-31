// Synthetic, local-only events. Never uses the real user's Codex directory.
#include "apps/shell/codex_notices.h"
#include <cassert>
#include <cstdio>
#include <cstdlib>
#include <filesystem>
#include <fstream>

namespace {
namespace fs = std::filesystem;
using Receiver = lume::shell::CodexNotices;
using Notice = lume::platform::windows::ReceivedIslandNotification;
void Append(const fs::path& path, const std::string& bytes, bool truncate = false) {
    std::ofstream out(path, std::ios::binary | (truncate ? std::ios::trunc : std::ios::app));
    out << bytes;
    out.close();
    assert(out.good());
}
std::string Event(const std::string& payload, const std::string& type = "event_msg") {
    SYSTEMTIME now{};
    GetSystemTime(&now);
    char stamp[32]{};
    sprintf_s(stamp, "%04u-%02u-%02uT%02u:%02u:%02u.%03uZ", now.wYear, now.wMonth, now.wDay,
              now.wHour, now.wMinute, now.wSecond, now.wMilliseconds);
    return "{\"timestamp\":\"" + std::string(stamp) + "\",\"type\":\"" + type + "\",\"payload\":" + payload + "}\n";
}
std::string Done(std::string id) {
    return Event("{\"type\":\"task_complete\",\"turn_id\":\"" + id + "\",\"last_agent_message\":\"private\"}");
}
void Quiet(Receiver& receiver) {
    Sleep(200);
    assert(receiver.Drain().empty());
}
Notice Wait(Receiver& receiver) {
    const auto deadline = GetTickCount64() + 3000;
    while (GetTickCount64() < deadline) {
        auto rows = receiver.Drain();
        if (!rows.empty()) {
            assert(rows.size() == 1 && rows.front().source == "ai" && rows.front().app == L"Codex" &&
                   rows.front().conversation.rfind(L"codex:",0)==0 &&
                   rows.front().conversation.find_first_not_of(L"0123456789",6)==std::wstring::npos);
            assert(rows.front().id.rfind("codex-local:", 0) == 0 && rows.front().id.find("private") == std::string::npos);
            return rows.front();
        }
        Sleep(20);
    }
    assert(false && "timeout waiting for synthetic event");
    return {};
}
}
int main() {
    _set_error_mode(_OUT_TO_STDERR);
    const auto home = fs::current_path() / L"synthetic-codex-home";
    if (fs::exists(home) || !SetEnvironmentVariableW(L"CODEX_HOME", home.c_str())) return 2;
    const auto base = home / L"sessions/2026/01/01";
    fs::create_directories(base);
    const auto file = base / "rollout-2026-01-01T01-02-03-00000000-1234-abcd-5678-100000000001.jsonl";
    const auto child = base / "rollout-2026-01-01T01-02-03-00000000-1234-abcd-5678-100000000002.jsonl";
    const auto fresh = base / "rollout-2026-01-01T01-02-03-00000000-1234-abcd-5678-100000000003.jsonl";
    const auto meta = Event(R"({"source":"vscode","thread_source":"user"})", "session_meta");
    const auto sub = Event(R"({"source":{"subagent":{"thread_spawn":{"depth":1}}}})", "session_meta");
    Append(file, meta + Done("before"));
    Append(child, sub);
    Receiver receiver;
    assert(!receiver.Ready());
    receiver.Configure(true);
    Quiet(receiver);
    assert(receiver.Ready());
    Append(file, Event(R"({"type":"function_call_output","output":"task_complete"})", "response_item"));
    Append(file, Event(R"({"type":"task_complete","turn_id":"failed","error":{"message":"failure"}})"));
    Append(file, Event(R"({"type":"turn_aborted","turn_id":"aborted"})"));
    Append(file, "{\"timestamp\":\"2001-01-01T00:00:00.000Z\",\"type\":\"event_msg\",\"payload\":{\"type\":\"task_complete\",\"turn_id\":\"stale\"}}\n");
    Append(child, Done("ignored"));
    Append(base / "other.jsonl", meta + Done("unrelated"));
    Quiet(receiver);
    const auto choice = Event(R"({"type":"function_call","name":"functions.request_user_input_async","call_id":"private-prompt","arguments":"private"})", "response_item");
    Append(file, choice.substr(0, choice.size() - 1));
    Quiet(receiver);
    Append(file, "\n");
    const auto question = Wait(receiver);
    assert(question.body == L"需要你选择，请在 Codex 中查看");
    Append(file, Event(R"({"type":"request_user_input","call_id":"private-prompt","questions":[{"question":"private"}]})"));
    Append(file, std::string(1200000, 'x') + "\n");
    Append(file, Done("private-done"));
    Append(file, Event(R"({"type":"turn_complete","turn_id":"private-done"})"));
    const auto done = Wait(receiver);
    assert(done.body == L"任务已完成" && done.id != question.id);
    Quiet(receiver);
    Append(fresh, meta + Done("new"));
    assert(Wait(receiver).body == done.body);
    Append(file, meta + Done("truncated"), true);
    Quiet(receiver);
    Append(file, Done("again"));
    assert(Wait(receiver).body == done.body);
    receiver.Configure(false);
    assert(!receiver.Ready());
    Append(file, Done("disabled"));
    Quiet(receiver);
    receiver.Configure(true);
    Quiet(receiver);
    {
        std::ofstream open(file, std::ios::binary | std::ios::app);
        open << Event(R"({"type":"request_user_input","call_id":"ask"})") << std::flush;
        assert(Wait(receiver).body == question.body);
    }
    // Enabling the independent preview switch must not replay anything.
    receiver.Configure(true, true);
    Quiet(receiver);
    assert(receiver.Ready());
    Append(child, Done("hidden-child"));
    Append(file, Event(R"({"type":"agent_message","phase":"commentary","message":"private","questions":[{"title":"private"}]})"));
    Append(file, Event(R"({"type":"message","role":"user","content":[{"type":"input_text","text":"private"}]})","response_item"));
    Append(file, Event(R"({"type":"function_call","name":"exec","call_id":"ignore","arguments":"request_user_input"})","response_item"));
    Append(file, Event(R"({"type":"function_call","namespace":"other","name":"request_user_input","call_id":"ignore2","arguments":"private"})","response_item"));
    Append(file, Event(R"({"type":"item_completed","item":{"type":"Reasoning","delivery":"async","questions":[{"title":"private"}]}})"));
    Quiet(receiver);
    Append(file, Event(R"({"type":"task_complete","turn_id":"new1","last_agent_message":"处理完成。\n第二行 ✅\n<oai-mem-citation>hidden</oai-mem-citation>","prompt":"private","reasoning":"private","error":null})"));
    const auto answer = Wait(receiver);
    assert(answer.title==L"Codex · 任务已完成"&&answer.body==L"处理完成。\n第二行 ✅");
    assert(answer.conversation==done.conversation);
    Append(file, Event(R"({"type":"function_call","name":"request_user_input","namespace":"functions","call_id":"new2","arguments":"{\"questions\":[{\"header\":\"hidden\",\"question\":\"先测试哪项？\",\"options\":[{\"label\":\"private\"}]},{\"question\":\"private\",\"isSecret\":true},{\"question\":\"明天继续吗？\"}],\"token\":\"private\"}"})","response_item"));
    const auto ask = Wait(receiver);
    assert(ask.title==L"Codex · 需要你选择"&&ask.body==L"先测试哪项？\n明天继续吗？");
    assert(ask.conversation == answer.conversation);
    Append(file, Event(R"({"type":"request_user_input","call_id":"new2","questions":[{"question":"先测试哪项？"}]})"));
    Append(file, Event(R"({"type":"agent_message","delivery":"async","message":"private","questions":[{"title":"先测试哪项？"},{"title":"明天继续吗？"}]})"));
    Quiet(receiver);
    Append(file, Event(R"({"type":"request_user_input","call_id":"new3","questions":[{"question":"保持当前设置吗？"}]})"));
    assert(Wait(receiver).body==L"保持当前设置吗？");
    Append(file, Event(R"({"type":"function_call","name":"functions.request_user_input_async","call_id":"new4","arguments":"{\"questions\":[{\"title\":\"选哪一项？\",\"options\":[\"private\"]}]}"})","response_item"));
    assert(Wait(receiver).body==L"选哪一项？");
    Append(file, Event(R"({"type":"item_completed","turn_id":"new5","item":{"type":"AgentMessage","id":"async1","delivery":"async","questions":[{"title":"新异步问题"}]}})"));
    assert(Wait(receiver).body==L"新异步问题");
    Append(file, Event(R"({"type":"agent_message","delivery":"async","questions":[{"title":"旧异步问题"}]})"));
    assert(Wait(receiver).body==L"旧异步问题");
    Append(file, Event(R"({"type":"request_user_input","call_id":"secret","questions":[{"question":"private","isSecret":true}]})"));
    assert(Wait(receiver).body==question.body);
    Append(file, Event(R"({"type":"task_complete","turn_id":"secret","last_agent_message":"Authorization: Bearer synthetic-token"})"));
    assert(Wait(receiver).body==done.body);
    Append(file, Event(R"({"type":"task_complete","turn_id":"hidden1","last_agent_message":"API Key = synthetic-value"})"));
    assert(Wait(receiver).body==done.body);
    Append(file, Event(R"({"type":"task_complete","turn_id":"hidden2","last_agent_message":"**密码** 为 synthetic-value"})"));
    assert(Wait(receiver).body==done.body);
    Append(file, Event(R"({"type":"task_complete","turn_id":"hidden3","last_agent_message":"<think>private</think>"})"));
    assert(Wait(receiver).body==done.body);
    Append(file, Event(std::string(R"({"type":"task_complete","turn_id":"long","last_agent_message":")") +
                       std::string(8190, 'x') + "😃尾部\"}"));
    const auto clipped=Wait(receiver);
    assert(clipped.body.size()==8191 && clipped.body.back()==L'…' && clipped.body[8189]==L'x');
    Append(fresh, Event(R"({"type":"turn_complete","turn_id":"new1","last_agent_message":"另一个会话"})"));
    const auto other = Wait(receiver);
    assert(other.body==L"另一个会话"&&other.conversation!=answer.conversation);
    const auto reverted=base / "rollout-2026-01-01T01-02-03-00000000-1234-abcd-5678-100000000001_00000000-1234-abcd-5678-100000000004.jsonl";
    Append(reverted,meta+Event(R"({"type":"turn_complete","turn_id":"revert","last_agent_message":"仍是原会话"})"));
    const auto revertedReply=Wait(receiver);
    assert(revertedReply.body==L"仍是原会话"&&revertedReply.conversation==answer.conversation);
    Append(file,Done("sensitive-queued"));
    Sleep(300);
    receiver.Configure(true,false);
    Quiet(receiver);
    Append(file,Done("again-in-private"));
    const auto hidden=Wait(receiver);
    assert(hidden.title==L"Codex"&&hidden.body==done.body);
    receiver.Shutdown();
    receiver.Shutdown();
    Quiet(receiver);
    std::puts("PASS: Codex opt-in, preview and redaction, completion, direct/async choices, stable grouping, dedup, open writer, stale, subagents and shutdown");
}
