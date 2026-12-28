"""Makes the RubsidianSans files: python3 make.py <folder with InterVariable*.ttf> <output folder>. Needs fontTools."""
import sys
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer
src,out=sys.argv[1:]
for f,it in(("InterVariable.ttf",0),("InterVariable-Italic.ttf",1)):
    for w,n in((400,"Regular"),(600,"SemiBold"),(700,"Bold")):
        t=TTFont(f"{src}/{f}"); ax={a.axisTag for a in t["fvar"].axes}
        loc={"wght":w}
        if "opsz" in ax: loc["opsz"]=14
        t=instancer.instantiateVariableFont(t,loc)
        style=(n+" Italic" if n!="Regular" else "Italic") if it else n
        t["OS/2"].usWeightClass=w
        name=t["name"]
        for i in(16,17,21,22,25): name.removeNames(nameID=i)
        for i,v in((1,"Rubsidian Sans"),(2,style),(4,"Rubsidian Sans "+style),(6,"RubsidianSans-"+style.replace(" ","")),(3,"RubsidianSans-"+style)):
            name.setName(v,i,3,1,0x409)
        name.removeNames(platformID=1)
        t["OS/2"].fsSelection=(t["OS/2"].fsSelection & ~0x61)|(1 if it else 0)|(0x20 if w==700 else 0)|(0x40 if w==400 and not it else 0)
        t["head"].macStyle=(1 if w==700 else 0)|(2 if it else 0)
        if "STAT" in t: del t["STAT"]
        t.save(f"{out}/RubsidianSans-{style.replace(' ','')}.ttf")
