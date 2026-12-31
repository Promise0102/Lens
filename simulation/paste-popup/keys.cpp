// Pure state transitions only. No Windows APIs, hooks, files, or user data.
#include "core/paste_selection.h"
#include <cassert>
#include <iostream>
using namespace lume::paste;
static void Capacity(){
    assert(DefaultLimit==5&&ClampLimit(-50)==1&&ClampLimit(500)==50);
    std::vector<std::wstring> rows;
    for(int i=0;i<80;++i)assert(Keep(rows,std::to_wstring(i),200));
    assert(rows.size()==50&&rows.front()==L"79"&&rows.back()==L"30");
    assert(Keep(rows,L"54",50)&&rows.size()==50&&rows.front()==L"54"&&rows.back()==L"30");
    Trim(rows,7);
    assert(rows.size()==7&&rows[1]==L"79"&&rows.back()==L"74");
    assert(Keep(rows,L"alone",0)&&rows.size()==1&&rows[0]==L"alone");
    Trim(rows,0);assert(rows.empty());
}
static void Wheel(){
    Selection selection;
    assert(selection.Wheel(120,true)==Effect::None);
    selection.Begin(0,50);
    assert(selection.Wheel(-120,true)==Effect::None&&selection.index==0);
    assert(selection.Tick(HoldMs,true)==Effect::Show);
    assert(selection.Wheel(120,false)==Effect::None);
    assert(selection.Wheel(60,true)==Effect::None);
    assert(selection.Wheel(59,true)==Effect::None);
    assert(selection.Wheel(1,true)==Effect::Show&&selection.index==49);
    assert(selection.Wheel(-240,true)==Effect::Show&&selection.index==1);
    assert(selection.Wheel(-40,true)==Effect::None&&selection.Wheel(40,true)==Effect::None);
    assert(selection.ReleaseV(true)==Effect::None);
    assert(selection.Wheel(-600,true)==Effect::Show&&selection.index==6);
    assert(selection.PressV(true)==Effect::Show&&selection.index==7);
    assert(selection.ReleaseCtrl()==Effect::None&&selection.Wheel(120,false)==Effect::None);
    assert(selection.ReleaseV(false)==Effect::Insert);
    assert(selection.Wheel(-120,true)==Effect::None);
    for(std::size_t count=0;count<=50;++count){
        for(int sign:{-1,1}){
            selection.Begin(0,count,false);assert(selection.Tick(HoldMs,true)==Effect::Show);
            assert(selection.Wheel(119*sign,true)==Effect::None&&selection.index==count);
            const auto first=selection.Wheel(sign,true);
            if(!count){
                assert(first==Effect::None&&selection.ReleaseV(false)==Effect::Cancel);
                continue;
            }
            assert(first==Effect::Show&&selection.index==(sign<0?0:count-1));
            for(std::size_t n=0;n<count;++n){
                assert(selection.Wheel(sign*120,true)==(count==1?Effect::None:Effect::Show));
                assert(selection.index<count);
            }
            assert(selection.index==(sign<0?0:count-1));
            assert(selection.Cancel()==Effect::Cancel&&selection.Wheel(sign*120,true)==Effect::None);
        }
    }
}
int main(){
    Capacity();Wheel();
    std::vector<std::wstring> list;
    assert(!Keep(list,L" \t")&&!Keep(list,std::wstring(65537,L'x')));
    for(int n=1;n<=8;++n)assert(Keep(list,std::to_wstring(n)));
    assert(list.size()==5&&list.front()==L"8"&&list.back()==L"4");
    assert(Keep(list,L"6")&&list.size()==5&&list.front()==L"6"&&list[1]==L"8");
    Selection s;
    s.Begin(10,0);assert(s.active);
    assert(s.Tick(10+HoldMs,true)==Effect::Show&&s.count==0);
    assert(s.ReleaseV(true)==Effect::None&&s.PressV(true)==Effect::None);
    assert(s.ReleaseV(false)==Effect::Cancel);
    s.Begin(10,0);assert(s.ReleaseV(true)==Effect::ShortPaste);
    for(std::size_t count=1;count<=5;++count){
        s.Begin(10,count,false);
        assert(s.Tick(10+HoldMs,true)==Effect::Show&&s.index==count);
        assert(s.ReleaseV(true)==Effect::None&&s.ReleaseCtrl()==Effect::Cancel);
        s.Begin(10,count,false);
        assert(s.Tick(10+HoldMs,true)==Effect::Show);
        assert(s.ReleaseV(true)==Effect::None&&s.PressV(true)==Effect::Show&&s.index==0);
        assert(s.ReleaseCtrl()==Effect::None&&s.ReleaseV(false)==Effect::Insert);
    }
    s.Begin(100,3);assert(s.Tick(100+HoldMs-1,true)==Effect::None);
    assert(s.ReleaseV(true)==Effect::ShortPaste);
    assert(s.ReleaseCtrl()==Effect::None);
    s.Begin(100,3);assert(s.ReleaseCtrl()==Effect::None);
    assert(s.Tick(100+HoldMs,false)==Effect::None);
    assert(s.ReleaseV(false)==Effect::ShortPaste);
    for(std::size_t count=1;count<=5;++count){
        for(int times=0;times<13;++times){
            for(bool ctrlFirst:{true,false}){
                s.Begin(105,count);
                assert(s.Tick(105+HoldMs,true)==Effect::Show&&s.index==0);
                for(int i=0;i<times;++i){
                    assert(s.PressV(true)==Effect::None); // OS repeat.
                    assert(s.ReleaseV(true)==Effect::None);
                    assert(s.PressV(true)==Effect::Show);
                }
                assert(s.index==static_cast<std::size_t>(times)%count);
                if(ctrlFirst){
                    assert(s.ReleaseCtrl()==Effect::None);
                    assert(s.ReleaseV(false)==Effect::Insert);
                }else{
                    assert(s.ReleaseV(true)==Effect::None);
                    assert(s.ReleaseCtrl()==Effect::Insert);
                }
                assert(!s.active&&s.ReleaseCtrl()==Effect::None&&s.ReleaseV(false)==Effect::None);
            }
        }
    }
    s.Begin(50,5);assert(s.Tick(50+HoldMs,true)==Effect::Show);
    assert(s.Cancel()==Effect::Cancel&&s.ReleaseV(false)==Effect::None);
    s.Begin(60,4);assert(s.Tick(30100,true)==Effect::Cancel);
    std::cout<<"PASS: 130 hold/key/release cases, 0-50 wheel wrap, fractions, batch motion, empty and unset selection, 1-50 retention and dedup\n";
}
