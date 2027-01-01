#include "core/dock/dock_ffi.h"
#include <deque>
#include <algorithm>
#include <map>

namespace lume::dock {
namespace {
// Borrowed views for one synchronous Rust transaction. The callback copies a
// complete result into staging memory before publishing it to the shell.
using ffi::Text;
using ffi::View;
using ffi::Bytes;
using ffi::Span;
enum class Transaction : unsigned {
    Validate, Encode, Decode, Pin, PinAt, Move, Unpin, Add, Arrange,
    Create, Rename, Delete, AddTo, RemoveFrom, Reorder, RemoveAdded, Hide, PinGroup, MoveInto, MoveOut, State, UpdateSettings
};
struct Settings {
    bool enabled, frosted, acrylic, transparent, reflection, systemTray,
         controlCenter, showNotificationArea, showRunning, runningPreview, animation, animateRestore,
         animateLaunch, animateClose, showStartMenu, launchpadEnabled, summonEnabled, launchpadMaximized,
         lumeVisible;
    int reflectionRatio, reflectionTransparency, animationDuration, edge, screen,
        iconScale, position, positionMode, positionOffset, bottomOffset,
        iconSpacing, launchpadScale, launchpadIconScale, lumePosition, summonMode;
    unsigned summonShortcutCode;
};
struct Folder { Text id,title; View<Text> paths; };
struct Snapshot {
    Settings fields;
    Text identity;
    View<Text> pinned,added,order,removed,dock;
    View<Folder> groups;
};
static_assert(sizeof(Settings)==84 && offsetof(Settings,reflectionRatio)==20);
struct Request {
    unsigned action;
    const ffi::Status* info;
    Text id,entry;
    View<Text> paths;
    std::size_t from,slot;
    void* context;
    Text (*lookup)(void*,Text,bool) noexcept;
    bool (*publish)(void*,const Snapshot*,Text) noexcept;
    View<Text> desktop;
};
extern "C" Change lens_dock_preferences(const Snapshot*,const Request*) noexcept;
extern "C" bool lens_dock_collection_id(Text) noexcept;

std::string Copy(Text text) { return text.len ? std::string(text.data,text.len) : std::string{}; }
std::vector<std::string> Copy(View<Text> rows) {
    std::vector<std::string> result;
    result.reserve(rows.len);
    for (std::size_t i=0;i<rows.len;++i) result.push_back(Copy(rows.data[i]));
    return result;
}
struct Context {
    const TextKey& key;
    std::string scratch,encoded;
    Preferences next;
    std::deque<std::vector<Text>> lists;
    bool failed = false,limited = false;
    View<Text> List(const std::vector<std::string>& items) {
        auto& texts=lists.emplace_back();
        texts.reserve(items.size());
        for (const auto& item:items) texts.push_back(Bytes(item));
        return Span(texts);
    }
    static Text Lookup(void* context,Text input,bool normalize) noexcept {
        auto& self=*static_cast<Context*>(context);
        try {
            const std::string_view raw(input.data,input.len);
            self.scratch=normalize ? organizer::NormalizeLocalPath(raw).value_or("") : self.key(raw);
            return Bytes(self.scratch);
        } catch (...) { self.failed=true; return {}; }
    }
    static bool Publish(void* context,const Snapshot* snapshot,Text encoded) noexcept {
        auto& self=*static_cast<Context*>(context);
        if (self.failed) return false;
        try {
            if (!snapshot) { self.encoded=Copy(encoded); return true; }
            self.limited=encoded.len!=0;
            const auto& src=*snapshot;
            auto& v=self.next;
            const auto& fields=src.fields;
            v.enabled=fields.enabled; v.frosted=fields.frosted;
            v.acrylic=fields.acrylic; v.transparent=fields.transparent;
            v.reflection=fields.reflection; v.systemTray=fields.systemTray;
            v.controlCenter=fields.controlCenter; v.showNotificationArea=fields.showNotificationArea;
            v.showRunning=fields.showRunning; v.runningPreview=fields.runningPreview;
            v.animation=fields.animation; v.animateRestore=fields.animateRestore;
            v.animateLaunch=fields.animateLaunch; v.animateClose=fields.animateClose;
            v.showStartMenu=fields.showStartMenu; v.launchpadEnabled=fields.launchpadEnabled;
            v.summonEnabled=fields.summonEnabled; v.launchpadMaximized=fields.launchpadMaximized;
            v.lumeVisible=fields.lumeVisible; v.reflectionRatio=fields.reflectionRatio;
            v.reflectionTransparency=fields.reflectionTransparency; v.animationDuration=fields.animationDuration;
            v.edge=static_cast<Edge>(fields.edge); v.screen=fields.screen;
            v.iconScale=fields.iconScale; v.position=fields.position;
            v.positionMode=fields.positionMode; v.positionOffset=fields.positionOffset;
            v.bottomOffset=fields.bottomOffset; v.iconSpacing=fields.iconSpacing;
            v.launchpadScale=fields.launchpadScale; v.launchpadIconScale=fields.launchpadIconScale;
            v.lumePosition=fields.lumePosition; v.summonMode=static_cast<SummonMode>(fields.summonMode);
            v.summonShortcutCode=fields.summonShortcutCode;
            v.screenIdentity=Copy(src.identity);
            v.pinned=Copy(src.pinned); v.added=Copy(src.added); v.order=Copy(src.order);
            v.removed=Copy(src.removed); v.dockCollections=Copy(src.dock);
            for (std::size_t i=0;i<src.groups.len;++i) {
                const auto& g=src.groups.data[i];
                v.collections.push_back({Copy(g.id),Copy(g.title),Copy(g.paths)});
            }
            return true;
        } catch (...) { return false; }
    }
};
Settings Describe(const Preferences& v) {
        return {
            v.enabled, v.frosted, v.acrylic, v.transparent, v.reflection,
            v.systemTray, v.controlCenter, v.showNotificationArea, v.showRunning, v.runningPreview,
            v.animation, v.animateRestore, v.animateLaunch, v.animateClose, v.showStartMenu,
            v.launchpadEnabled, v.summonEnabled, v.launchpadMaximized, v.lumeVisible, v.reflectionRatio,
            v.reflectionTransparency, v.animationDuration, static_cast<int>(v.edge), v.screen, v.iconScale,
            v.position, v.positionMode, v.positionOffset, v.bottomOffset, v.iconSpacing,
            v.launchpadScale, v.launchpadIconScale, v.lumePosition, static_cast<int>(v.summonMode), v.summonShortcutCode
        };
}
Change Apply(Transaction action,const Preferences& v,const TextKey& key,Preferences* result,
             std::string_view id={},std::string_view entry={},const std::vector<std::string>& paths={},
             std::size_t from=0,std::size_t slot=0,std::string* encoded=nullptr,const ffi::Status* info=nullptr,
             const ffi::SessionArgs* session=nullptr) {
    if (!key && action!=Transaction::State && action!=Transaction::UpdateSettings && action!=Transaction::Encode && action!=Transaction::Move &&
        action!=Transaction::Create && action!=Transaction::Delete && action!=Transaction::Rename)
        return Change::Invalid;
    try {
        Context ctx{key};
        if (action==Transaction::State) {
            // No paths or user-authored text cross this status boundary.
            const auto fields=Describe(v);
            const Snapshot input{fields,{},{},{},{},{},{},{}};
            const Request request{static_cast<unsigned>(action),info,{},{},{},0,0,&ctx,Context::Lookup,Context::Publish,{}};
            const auto resultCode=lens_dock_preferences(&input,&request);
            if (encoded&&resultCode==Change::Changed) *encoded=std::move(ctx.encoded);
            return resultCode;
        }
        std::vector<Folder> groups;
        for (const auto& g:v.collections) groups.push_back({Bytes(g.id),Bytes(g.title),ctx.List(g.paths)});
        const auto fields=Describe(v);
        const Snapshot input{fields,Bytes(v.screenIdentity),ctx.List(v.pinned),ctx.List(v.added),
            ctx.List(v.order),ctx.List(v.removed),ctx.List(v.dockCollections),Span(groups)};
        const Request request{static_cast<unsigned>(action),info,Bytes(id),Bytes(entry),ctx.List(paths),from,slot,
            &ctx,Context::Lookup,Context::Publish,session?ctx.List(session->desktop):View<Text>{}};
        const auto status=lens_dock_preferences(&input,&request);
        if (ctx.failed) return Change::Invalid;
        if (session && session->limited) *session->limited=ctx.limited || status==Change::Limit;
        if (status==Change::Changed) {
            if (result) *result=std::move(ctx.next);
            if (encoded) *encoded=std::move(ctx.encoded);
        }
        return status;
    } catch (...) { return Change::Invalid; }
}
struct Members {
    const Collection& group;
    const TextKey& key;
    static bool Accept(void* context,std::size_t index) noexcept {
        const auto& self=*static_cast<Members*>(context);
        try{return self.key&&!self.key(self.group.paths[index]).empty();}catch(...){return false;}
    }
    ffi::Plan Plan(bool preview){return ffi::lens_dock_members(group.paths.size(),preview,this,Accept);}
};
// Stable storage for normalized keys. No Rust view survives the model call.
struct Keys {
    std::deque<std::string> storage;
    ffi::Text Add(std::string key) {
        storage.push_back(std::move(key));
        return ffi::Bytes(storage.back());
    }
};
}  // namespace

std::string ffi::State(const Preferences& value,const ffi::Status& status) {
    std::string text;
    Apply(Transaction::State,value,{},nullptr,{},{},{},0,0,&text,&status);
    return text;
}
Change ffi::EditSession(Preferences& value,const TextKey& key,SessionEdit op,const SessionArgs& args) {
    static_assert(static_cast<unsigned>(Transaction::UpdateSettings)+1==static_cast<unsigned>(SessionEdit::CreateFirst));
    static_assert(static_cast<unsigned>(SessionEdit::FlatMenu)==34);
    return Apply(static_cast<Transaction>(op),value,key,&value,args.id,args.entry,args.paths,args.from,args.slot,
        nullptr,nullptr,&args);
}
bool ffi::UpdateSettings(Preferences& value,std::size_t code,std::size_t argument) {
    return Apply(Transaction::UpdateSettings,value,{},&value,{},{},{},code,argument)==Change::Changed;
}
bool ValidPosition(int value) { return value >= MinPosition && value <= MaxPosition; }
bool ValidPositionMode(int value) { return value >= PositionCenter && value <= PositionRight; }
bool ValidPositionOffset(int value) { return value >= MinPositionOffset && value <= MaxPositionOffset; }
bool ValidBottomOffset(int value) { return value >= MinBottomOffset && value <= MaxBottomOffset; }
bool ValidIconSpacing(int value) { return value >= MinIconSpacing && value <= MaxIconSpacing; }
bool ValidSummonShortcut(unsigned code) noexcept { return ffi::lens_dock_shortcut(code); }
bool ValidLumePosition(int value, std::size_t pinnedCount) {
    return value >= 0 && static_cast<std::size_t>(value) <= std::min(pinnedCount, MaxPinned);
}
bool Valid(const Preferences& value, const TextKey& pathKey) {
    return Apply(Transaction::Validate,value,pathKey,nullptr)==Change::Unchanged;
}
bool Encode(const Preferences& value, std::string& output) {
    return Apply(Transaction::Encode,value,{},nullptr,{},{},{},0,0,&output)==Change::Changed;
}
bool Decode(const std::string& input, Preferences& output, const TextKey& pathKey) {
    return Apply(Transaction::Decode,Preferences{},pathKey,&output,{},input)==Change::Changed;
}

std::string EntryName(std::string_view path) {
    return Copy(ffi::lens_dock_entry_name(Bytes(path)));
}
std::vector<std::string> ffi::PreviewPaths(const Collection& collection,const TextKey& key){
    Members members{collection,key};
    const Rows rows(members.Plan(true));
    std::vector<std::string> result;result.reserve(rows.size());
    for(const auto& row:rows)result.push_back(collection.paths[row.source]);
    return result;
}

std::string CollectionKey(std::string_view id) { return "collection:" + std::string(id); }
bool IsCollectionKey(std::string_view value) {
    return value.rfind("collection:", 0) == 0 && lens_dock_collection_id(Bytes(value.substr(11)));
}
const Collection* FindCollection(const Preferences& value, std::string_view id) {
    const auto found = std::find_if(value.collections.begin(), value.collections.end(),
                                    [&](const auto& collection) { return collection.id == id; });
    return found == value.collections.end() ? nullptr : &*found;
}
std::vector<Entry> CollectionItems(const Collection& collection, const TextKey& pathKey) {
    std::vector<Entry> items;
    Members members{collection,pathKey};
    const ffi::Rows rows(members.Plan(false));
    items.reserve(rows.size());
    for(const auto& row:rows){
        const auto& path=collection.paths[row.source];
        items.push_back({path,EntryName(path),true});
    }
    return items;
}

std::vector<Entry> LaunchpadItems(const std::vector<std::string>& desktop, const std::vector<std::string>& added,
                                  const std::vector<std::string>& order, const TextKey& pathKey, const TextKey& searchKey,
                                  const std::vector<Collection>& collections,
                                  const std::vector<std::string>& removed) {
    std::vector<Entry> items;
    if (!pathKey) return items;
    Keys keys;
    std::vector<ffi::Text> hidden,dismissed,ranks;
    for (const auto& path : removed) dismissed.push_back(keys.Add(pathKey(path)));
    for (const auto& collection : collections)
        for (const auto& path : collection.paths) hidden.push_back(keys.Add(pathKey(path)));
    for (const auto& path : order)
        ranks.push_back(IsCollectionKey(path) ? ffi::Bytes(path) : keys.Add(pathKey(path)));
    for (const auto& path : desktop) items.push_back({path, EntryName(path)});
    for (const auto& path : added) items.push_back({path, EntryName(path)});
    for (const auto& collection : collections) {
        Entry entry{CollectionKey(collection.id), collection.title, true, true, collection.id};
        entry.previewPaths=ffi::PreviewPaths(collection,pathKey);
        items.push_back(std::move(entry));
    }
    std::vector<ffi::Candidate> candidates;
    candidates.reserve(items.size());
    for (const auto& item : items) {
        candidates.push_back({item.collection ? ffi::Bytes(item.path) : keys.Add(pathKey(item.path)),
                              keys.Add(searchKey(item.name)),ffi::Bytes(item.name)});
    }
    const ffi::Rows plan(ffi::lens_dock_launchpad(ffi::Span(candidates),desktop.size(),desktop.size()+added.size(),
                                                 ffi::Span(hidden),ffi::Span(dismissed),ffi::Span(ranks)));
    std::vector<Entry> sorted;
    sorted.reserve(plan.size());
    for (const auto& row : plan) {
        items[row.source].added = row.active;
        sorted.push_back(std::move(items[row.source]));
    }
    return sorted;
}

std::vector<std::string> Moved(const std::vector<Entry>& items, std::size_t from, std::size_t to) {
    std::vector<std::string> paths;
    const ffi::Rows plan(ffi::lens_dock_moved(items.size(), from, to));
    paths.reserve(plan.size());
    for (const auto& row : plan) paths.push_back(items[row.source].path);
    return paths;
}

std::vector<Entry> Filter(const std::vector<Entry>& items, std::string_view query, const TextKey& searchKey) {
    if (!searchKey) return items;
    Keys keys;
    const auto term = searchKey(query);
    std::vector<ffi::Text> names;
    names.reserve(items.size());
    for (const auto& item : items) names.push_back(keys.Add(searchKey(item.name)));
    const ffi::Rows plan(ffi::lens_dock_filter(ffi::Bytes(term), ffi::Span(names)));
    std::vector<Entry> result;
    result.reserve(plan.size());
    for (const auto& row : plan) result.push_back(items[row.source]);
    return result;
}

int PageCount(std::size_t items) { return ffi::lens_dock_pages(items); }
std::vector<Entry> PageItems(const std::vector<Entry>& items, int page) {
    const auto range = ffi::lens_dock_page(items.size(),page);
    return {items.begin()+static_cast<std::ptrdiff_t>(range.start),items.begin()+static_cast<std::ptrdiff_t>(range.end)};
}

namespace {
std::vector<Item> Compose(const ffi::Options& options, const std::vector<std::string>& pinned,
                         const std::vector<std::string>& targets, const std::vector<RunningApp>& running,
                         const TextKey& pathKey, std::string_view lumePath, std::vector<Item> groups) {
    Keys keys;
    std::vector<ffi::Text> pins;
    for (std::size_t i = 0; i < pinned.size(); ++i) {
        pins.push_back(keys.Add(pathKey(i < targets.size() && !targets[i].empty() ? targets[i] : pinned[i])));
    }
    std::vector<ffi::App> apps;
    for (const auto& app : running) apps.push_back({keys.Add(pathKey(app.executable)),app.asWindows});
    std::vector<std::vector<ffi::Text>> members(groups.size());
    std::vector<ffi::View<ffi::Text>> collections;
    for (std::size_t i=0; i<groups.size(); ++i) {
        for (const auto& program : groups[i].collectionPrograms) members[i].push_back(keys.Add(pathKey(program)));
        collections.push_back(ffi::Span(members[i]));
    }
    const RunningApp manager{std::string(lumePath),"Lens"};
    const auto appAt = [&](std::size_t index) -> const RunningApp& {
        return index == running.size() ? manager : running[index];
    };
    const auto managerKey = pathKey && (!lumePath.empty() || options.animation) ? pathKey(lumePath) : std::string{};
    const ffi::Rows plan(ffi::lens_dock_compose(&options,ffi::Span(pins),ffi::Span(apps),
                                               ffi::Bytes(managerKey),ffi::Span(collections)));
    std::vector<Item> items;
    items.reserve(plan.size());
    for (const auto& row : plan) {
        const auto i = row.source;
        if (row.kind == ffi::Animate) {
            const auto& app = appAt(i);
            auto& windows = items.back().animationWindows;
            windows.insert(windows.end(),app.windows.begin(),app.windows.end());
            if (app.windows.empty() && app.frontWindow) windows.push_back(app.frontWindow);
            continue;
        }
        switch (static_cast<Kind>(row.kind)) {
        case Kind::Launchpad: items.push_back({Kind::Launchpad,{},"启动台"}); break;
        case Kind::StartMenu: items.push_back({Kind::StartMenu,{},"开始菜单"}); break;
        case Kind::Collection: items.push_back(std::move(groups[i])); break;
        case Kind::Lume: items.push_back({Kind::Lume,manager.executable,"Lens",false,i}); break;
        case Kind::Pinned:
            items.push_back({Kind::Pinned,pinned[i],EntryName(pinned[i]),row.active,i});
            if (i < targets.size()) items.back().target = targets[i];
            if (row.program != static_cast<std::size_t>(-1)) items.back().runningProgram = appAt(row.program).executable;
            break;
        case Kind::Running: {
            const auto& app = appAt(i);
            items.push_back({Kind::Running,app.executable,app.name.empty()?EntryName(app.executable):app.name,true});
            if (row.active) items.back().window = app.frontWindow;
            break;
        }
        case Kind::Separator: items.push_back({Kind::Separator}); break;
        case Kind::SystemTray: items.push_back({Kind::SystemTray,{},"控制中心"}); break;
        case Kind::NotificationArea: items.push_back({Kind::NotificationArea,{},"系统托盘"}); break;
        default: break;
        }
    }
    return items;
}

} // namespace

std::vector<Item> DockItems(const std::vector<std::string>& pinned, const std::vector<std::string>& targets,
                            const std::vector<RunningApp>& running, const TextKey& pathKey,
                            bool lumeVisible, int lumePosition, std::string_view lumePath, bool systemTray,
                            bool showRunning, bool runningPreview) {
    const ffi::Options options{lumePosition,true,false,lumeVisible,false,showRunning,runningPreview,false,systemTray,false};
    return Compose(options,pinned,targets,running,pathKey,lumePath,{});
}

Change Pin(Preferences& value, std::string_view path, const TextKey& pathKey) {
    return Apply(Transaction::Pin,value,pathKey,&value,{},path);
}

void AppendWindows(std::vector<Item>& items, const std::vector<ProgramWindow>& windows) {
    if (windows.empty()) return;
    const bool separated = std::any_of(items.begin(), items.end(), [](const Item& item) { return item.kind == Kind::Separator; });
    if (!separated) items.push_back({Kind::Separator, {}, {}, false});
    for (const auto& window : windows) {
        if (!window.handle) continue;
        Item item{Kind::Window, window.executable, window.title.empty() ? EntryName(window.executable) : window.title, false};
        item.window = window.handle;
        items.push_back(std::move(item));
    }
}

std::vector<Item> DockItemsFor(const Preferences& prefs, const std::vector<std::string>& targets,
                            const std::vector<RunningApp>& running, const TextKey& pathKey,
                            std::string_view lumePath, bool managerOpen,
                            const std::map<std::string, std::vector<std::string>>& collectionTargets) {
    std::vector<Item> groups;
    for (const auto& id : prefs.dockCollections) {
        const auto* c = FindCollection(prefs,id);
        if (!c) continue;
        Item item{Kind::Collection, CollectionKey(id), c->title};
        item.previewPaths=ffi::PreviewPaths(*c,pathKey);
        const auto programs = collectionTargets.find(id);
        if (prefs.animation && programs != collectionTargets.end()) item.collectionPrograms = programs->second;
        groups.push_back(std::move(item));
    }
    const ffi::Options options{prefs.lumePosition,prefs.launchpadEnabled,prefs.showStartMenu,prefs.lumeVisible,
        managerOpen && !lumePath.empty(),prefs.showRunning,prefs.runningPreview,prefs.animation,
        SystemTrayAvailable && prefs.controlCenter,prefs.showNotificationArea};
    return Compose(options,prefs.pinned,targets,running,pathKey,lumePath,std::move(groups));
}

void KeepControlCenterLast(std::vector<Item>& items) {
    const auto found = std::find_if(items.begin(), items.end(), [](const Item& item) { return item.kind == Kind::SystemTray; });
    if (found == items.end() || found + 1 == items.end()) return;
    const auto center = *found;
    items.erase(found);
    if (!items.empty() && items.back().kind != Kind::Separator) items.push_back({Kind::Separator, {}, {}, false});
    items.push_back(center);
}

Change Unpin(Preferences& value, std::string_view path, const TextKey& pathKey) {
    return Apply(Transaction::Unpin,value,pathKey,&value,{},path);
}
bool IsPinned(const Preferences& value, std::string_view path, const TextKey& pathKey) {
    if (!pathKey) return false;
    const auto key=pathKey(path);
    return std::any_of(value.pinned.begin(),value.pinned.end(),[&](const auto& item){return pathKey(item)==key;});
}
Change Add(Preferences& value, const std::vector<std::string>& paths, const TextKey& pathKey) {
    return Apply(Transaction::Add,value,pathKey,&value,{},{},paths);
}
Change MovePinned(Preferences& value, std::size_t from, std::size_t to) {
    return Apply(Transaction::Move,value,{},&value,{},{},{},from,to);
}
Change PinAt(Preferences& value, std::string_view path, std::size_t index, const TextKey& pathKey) {
    return Apply(Transaction::PinAt,value,pathKey,&value,{},path,{},0,index);
}
Change Arrange(Preferences& value, std::vector<std::string> order, const TextKey& pathKey) {
    return Apply(Transaction::Arrange,value,pathKey,&value,{},{},order);
}
Change CreateCollection(Preferences& value, std::string id, std::string title) {
    return Apply(Transaction::Create,value,{},&value,id,title);
}
Change RenameCollection(Preferences& value, std::string_view id, std::string_view title) {
    return Apply(Transaction::Rename,value,{},&value,id,title);
}
Change DeleteCollection(Preferences& value, std::string_view id) {
    return Apply(Transaction::Delete,value,{},&value,id);
}
Change AddToCollection(Preferences& value, std::string_view id, const std::vector<std::string>& paths,
                       const TextKey& pathKey) {
    return Apply(Transaction::AddTo,value,pathKey,&value,id,{},paths);
}
Change RemoveFromCollection(Preferences& value, std::string_view id, std::string_view path,
                            const TextKey& pathKey) {
    return Apply(Transaction::RemoveFrom,value,pathKey,&value,id,path);
}
Change ArrangeCollection(Preferences& value, std::string_view id, std::vector<std::string> paths,
                         const TextKey& pathKey) {
    return Apply(Transaction::Reorder,value,pathKey,&value,id,{},paths);
}
Change RemoveAdded(Preferences& value, std::string_view path, const TextKey& pathKey) {
    return Apply(Transaction::RemoveAdded,value,pathKey,&value,{},path);
}
Change RemoveFromLaunchpad(Preferences& value, std::string_view path, const std::vector<std::string>& desktop,
                           const TextKey& pathKey) {
    return Apply(Transaction::Hide,value,pathKey,&value,{},path,desktop);
}
Change PinCollection(Preferences& value, std::string_view id, const TextKey& pathKey) {
    return Apply(Transaction::PinGroup,value,pathKey,&value,id);
}
Change MoveToDockCollection(Preferences& value, std::string_view id, const std::vector<std::string>& paths,
                             const TextKey& pathKey) {
    return Apply(Transaction::MoveInto,value,pathKey,&value,id,{},paths);
}
Change MoveFromDockCollection(Preferences& value, std::string_view id, std::string_view path,
                               std::size_t slot, const TextKey& pathKey) {
    return Apply(Transaction::MoveOut,value,pathKey,&value,id,path,{},0,slot);
}
bool Movable(const Item& item) { return ffi::lens_dock_movable(item.kind); }
bool Removable(const Item& item) { return Movable(item); }
std::string MotionKey(const Item& item) {
    return std::to_string(static_cast<int>(item.kind)) + "|" + item.path +
           (item.kind == Kind::Window && item.window ? "#" + std::to_string(item.window) : std::string{});
}
}  // namespace lume::dock
