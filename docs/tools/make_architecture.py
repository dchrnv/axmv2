#!/usr/bin/env python3
"""Генерирует docs/architecture.svg (схема устройства ядра, стиль «тушь»).
Запуск: python3 docs/tools/make_architecture.py [путь_вывода]
Правится текст блоков в этом файле; схема пересобирается целиком."""
from xml.sax.saxutils import escape as E
INK="#1d1b19"; INK2="#5a554d"; PAPER="#f2ecdf"; RED="#a63a2c"
out=[]
def a(s): out.append(s)
def text(x,y,s,size=15,fill=INK,family="serif",weight="normal",style="normal",anchor="start"):
    fam={"serif":"'Noto Serif','PT Serif',Georgia,'Times New Roman',serif",
         "mono":"'JetBrains Mono','DejaVu Sans Mono',Consolas,monospace"}[family]
    a(f'<text x="{x}" y="{y}" font-family="{fam}" font-size="{size}" fill="{fill}" font-weight="{weight}" font-style="{style}" text-anchor="{anchor}">{E(s)}</text>')
def lines(x,y,ls,size=15,lh=22,fill=INK,**kw):
    for i,l in enumerate(ls): text(x,y+i*lh,l,size,fill,**kw)

W,H=1200,1612
a(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" width="{W}" height="{H}">')
a('''<title>axmg: устройство ядра</title>
<defs>
<filter id="ink" x="-5%" y="-5%" width="110%" height="110%">
 <feTurbulence type="turbulence" baseFrequency="0.03" numOctaves="3" seed="7" result="n"/>
 <feDisplacementMap in="SourceGraphic" in2="n" scale="3.2" xChannelSelector="R" yChannelSelector="G"/>
</filter>
<filter id="paper" x="0" y="0" width="100%" height="100%">
 <feTurbulence type="fractalNoise" baseFrequency="0.9" numOctaves="2" seed="3" result="t"/>
 <feColorMatrix in="t" type="matrix" values="0 0 0 0 0.35  0 0 0 0 0.3  0 0 0 0 0.22  0 0 0 0.09 0"/>
</filter>
<linearGradient id="wash" x1="0" y1="0" x2="0" y2="1">
 <stop offset="0" stop-color="#1d1b19" stop-opacity="0.10"/>
 <stop offset="1" stop-color="#1d1b19" stop-opacity="0.025"/>
</linearGradient>
<marker id="ah" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="9" markerHeight="9" orient="auto-start-reverse">
 <path d="M1 1 L9 5 L1 9 L3.2 5 Z" fill="#1d1b19"/>
</marker>
</defs>''')
a(f'<rect width="{W}" height="{H}" fill="{PAPER}"/>')
a(f'<rect width="{W}" height="{H}" filter="url(#paper)"/>')

shapes=[]  # drawn with ink filter
def box(x,y,w,h,num,title,file):
    shapes.append(f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="16" fill="url(#wash)" stroke="{INK}" stroke-width="2.4"/>')
    shapes.append(f'<rect x="{x+3}" y="{y+3}" width="{w}" height="{h}" rx="16" fill="none" stroke="{INK}" stroke-opacity="0.22" stroke-width="1.2"/>')
    # brush underline (tapered)
    shapes.append(f'<path d="M{x+22},{y+50} C{x+90},{y+46} {x+170},{y+53} {x+250},{y+49} C{x+170},{y+55} {x+90},{y+54} {x+22},{y+50} Z" fill="{INK}" fill-opacity="0.75"/>')
    labels.append((x,y,num,title,file,w))
labels=[]
def arrow(d,dash=False,label=None,lx=0,ly=0):
    da=' stroke-dasharray="7 6"' if dash else ''
    shapes.append(f'<path d="{d}" fill="none" stroke="{INK}" stroke-width="2.2" stroke-linecap="round"{da} marker-end="url(#ah)"/>')
    if label: labels2.append((lx,ly,label))
labels2=[]
def node(cx,cy,r=14,t=""):
    shapes.append(f'<circle cx="{cx}" cy="{cy}" r="{r}" fill="{PAPER}" stroke="{INK}" stroke-width="2"/>')
    if t: tnodes.append((cx,cy+5,t))
tnodes=[]
def pill(cx,cy,w,h,t=None):
    shapes.append(f'<rect x="{cx-w/2}" y="{cy-h/2}" width="{w}" height="{h}" rx="{h/2}" fill="{PAPER}" stroke="{INK}" stroke-width="2"/>')
    if t: tnodes.append((cx,cy+5,t))
def line(x1,y1,x2,y2,op=0.8,w=1.8):
    shapes.append(f'<path d="M{x1},{y1} L{x2},{y2}" stroke="{INK}" stroke-opacity="{op}" stroke-width="{w}" stroke-linecap="round" fill="none"/>')

# ---------- boxes
LX,LW=60,640; RX,RW=760,380
box(LX,150,LW,130,"1","Единицы входа","utf8.rs")
box(LX,320,LW,340,"2","Хранилище","store.rs")
box(LX,700,LW,140,"3","Колесо","wheel.rs · merge.rs")
box(LX,880,LW,250,"4","Фокус и забывание","death.rs")
box(RX,150,RW,210,"","Распознаватель","recognizer.rs")
box(RX,400,RW,250,"","Порт","port.rs")
box(RX,690,RW,250,"","Ассоциации","cooc · ppmi · recall")
box(RX,980,RW,180,"","Удивление","surprise.rs")
box(LX,1190,1080,140,"5","Хранение","persist.rs · engine.rs")
box(LX,1370,1080,120,"6","Фасад Axmg","engine.rs")

# arrows main
arrow("M380,282 C382,296 378,308 380,318")
arrow("M380,662 C382,676 378,690 380,698")
arrow("M380,842 C382,856 378,868 380,878")
arrow("M760,330 C740,336 720,334 702,338",True,"читает",708,322)
arrow("M760,560 C735,560 730,600 730,760 C730,860 730,930 702,985",True,"Focus",738,674)
arrow("M380,1132 C382,1160 378,1172 380,1188")
arrow("M950,1162 C952,1172 948,1180 950,1188")
arrow("M600,1332 C602,1345 598,1358 600,1368")
arrow("M600,1492 C602,1506 598,1518 600,1530")

# store DAG
node(0,0)  # dummy to keep order
shapes.pop(); tnodes.pop() if tnodes else None
pill(280,392+2,150,30,"привет мир")
pill(190,462,92,30,"привет"); pill(370,462,70,30,"мир")
line(250,407,205,447); line(310,407,355,447)
for i,ch in enumerate("привет"):
    cx=95+i*38; node(cx,525,13,ch); line(190,477,cx,512,0.6,1.5)
for i,ch in enumerate("мир"):
    cx=332+i*38; node(cx,525,13,ch); line(370,477,cx,512,0.6,1.5)
shapes.append(f'<rect x="76" y="588" width="368" height="34" rx="17" fill="{INK}" fill-opacity="0.82"/>')
for i in range(6): line(95+i*38,538,95+i*38,588,0.45,1.3)
for i in range(3): line(332+i*38,538,332+i*38,588,0.45,1.3)

# epochs in focus box
for i,(lab) in enumerate(["R−2","R−1","R"]):
    x=84+i*135
    shapes.append(f'<rect x="{x}" y="940" width="104" height="46" rx="12" fill="{INK}" fill-opacity="{0.07+0.07*i}" stroke="{INK}" stroke-width="2"/>')
    tnodes.append((x+52,969,lab))
    if i<2: arrow(f"M{x+108},963 L{x+130},963")
shapes.append(f'<path d="M490,950 C505,950 505,980 490,980" fill="none" stroke="{INK}" stroke-width="2"/>')
labels2.append((512,962,"корни: касания за 3"));labels2.append((512,980,"оборота + 256 байт"))

# assoc mini graph
node(800,825,13); node(870,795,13); node(930,840,13); node(1010,810,13); node(1085,845,13)
for (a1,b1,c1,d1) in [(813,821,857,799),(883,800,918,835),(943,838,997,813),(1023,814,1073,841),(813,830,917,839)]:
    line(a1,b1,c1,d1,0.7,1.8)
labels2.append((896,792,"+3.8")); labels2.append((1030,795,"+2.4")); labels2.append((985,862,"+4.7"))

# persist cylinders
for i,(nm) in enumerate(["body","death_log","counts"]):
    x=90+i*165
    shapes.append(f'<path d="M{x},1262 v28 a52,9 0 0 0 104,0 v-28" fill="url(#wash)" stroke="{INK}" stroke-width="2"/>')
    shapes.append(f'<ellipse cx="{x+52}" cy="1262" rx="52" ry="9" fill="{PAPER}" stroke="{INK}" stroke-width="2"/>')
    tnodes.append((x+52,1283,nm))
shapes.append(f'<rect x="588" y="1252" width="150" height="42" rx="12" fill="{PAPER}" stroke="{INK}" stroke-width="2" stroke-dasharray="6 5"/>')
tnodes.append((663,1278,"timeline.jsonl"))

# consumers
for i,(nm,w) in enumerate([("агент LLM",120),("harness · JSON",150),("потоки событий",150),("озвучка",100)]):
    cx=[270,450,640,800][i]
    pill(cx,1552,w,34,nm)

a('<g filter="url(#ink)">'); out.extend(shapes); a('</g>')

# seal: марка Axiom (Icon/axiom-mark-dark.svg) и название
EMBER="#a34b00"
a(f'<rect x="888" y="34" width="238" height="74" rx="14" fill="{EMBER}"/>')
a('<g transform="translate(946,71) scale(0.62)" fill="none" stroke-linecap="round">'
  '<path d="M-36 -10V10M-24 -10V10M-12 -10V10M12 -10V10M24 -10V10M36 -10V10" stroke="#fffcf8" stroke-width="4"/>'
  '<path d="M0 -34V34" stroke="#ea863f" stroke-width="4"/></g>')
text(1000,82,"Axiom",32,"#fffcf8","serif","bold")

# titles
text(60,78,"axmg",46,INK,"serif","bold")
text(60,112,"ассоциативная память на Merkle-DAG · устройство ядра axmv2",18,INK2,"serif",style="italic")
for (x,y,num,title,file,w) in labels:
    tt=(num+" · " if num else "")+title
    text(x+24,y+36,tt,22,INK,"serif","bold")
    text(x+w-20,y+34,file,13,INK2,"mono",anchor="end")
for (cx,cy,t) in tnodes:
    sz=13 if len(t)<=3 else 14
    fam="serif" if len(t)<=12 and not t.endswith(("jsonl","log")) and t not in("body","counts","death_log") else "mono"
    fill=INK
    text(cx,cy,t,sz,fill,"mono" if t in("body","counts","death_log","timeline.jsonl") else "serif",anchor="middle")
for (x,y,t) in labels2:
    text(x,y,t,13.5,INK2,"serif",style="italic")
text(105,616,"уровень 0 · 256 байт 0x00…0xFF",14,PAPER,"serif",anchor="start")
text(60,642,"",1)

# paragraphs
lines(LX+24,LX+0,[] ) if False else None
lines(84,226,["Поток байт режется на единицы: корректный символ UTF-8",
              "(2–4 байта) — одна единица, с первой встречи; остальные",
              "байты — одиночные. Языка и алфавита код не знает."],15,22,INK)
lines(470,396,["id = SHA-256(уровень, дети):","одинаковое содержимое —","один токен.","","Тела токенов только","дописываются.","","Счётчики — отдельный вид,","сохраняются снимком."],14.5,22)
lines(84,784,["Оборот — порция потока до 64 КБ, режется по границе символа.",
              "Пара, встреченная не менее 2 раз, рождает токен следующего уровня.",
              "Единственное время системы — номер оборота."],15,22)
lines(84,1030,["Достижимость от корней вниз по составу: поглощённый токен жив.",
               "Срез 25% пограничных с наименьшим PPMI-весом → событие Cut.",
               "Cut окончателен: токен возвращается только прямым касанием.",
               "Лог только дописывается: Focus · Unfocus · Cut, тела токенов целы."],15,23)
lines(RX+24,226,["Shift-reduce, только чтение:","ищет готовые составы,","ничего не рождает.","Символ на стыке чанков достраивается,","результат не зависит от нарезки."],14.5,22)
lines(RX+24,474,["снимок базы (только чтение)","→ распознать → Умеренность → Focus","","Умеренность отсекает перенасыщенный","хвост распределения; порог холодных","токенов по умолчанию выключен.","В фасаде: Axmg::receive"],14.5,22)
lines(RX+24,878,["PPMI по окну со-встречаемости,","разреженная матрица, без эмбеддингов.","recall(запрос) → ассоциации + контекст"],14.5,22)
lines(RX+24,1056,["S-static: сжатие замороженным словарём.","S-growth: прирост на пробном прогоне","(клон стора, настоящий не меняется).","Вердикт: знакомое · рост · шум;","порог 1.25 — без калибровки."],14.5,22)
lines(84,1250+0,[],1) if False else None
text(780,1270,"Одна транзакция redb: тела, события, счётчики.",14.5,INK)
lines(84,1308,[],1)
text(84,1321,"Холодный старт проверяет DAG и восстанавливает счётчики и точные байты журнала.",14.5,INK2,style="italic")
text(84,1466,"Axmg::in_memory · open · ingest · recall · receive · focus · prompt_context · check_surprise · save",15,INK,"mono")
text(84,1440,"Единый вход для внешних модулей: ядро собирается библиотекой, работает без нейросетей.",15,INK)
text(600,1600,"AGPL-3.0 · Rust 2024 · все названия модулей — файлы в shelf/src",12.5,INK2,anchor="middle",style="italic")
a('</svg>')
import os,sys
OUT=sys.argv[1] if len(sys.argv)>1 else os.path.join(os.path.dirname(os.path.abspath(__file__)),'..','architecture.svg')
open(OUT,'w',encoding='utf-8').write("\n".join(out))
