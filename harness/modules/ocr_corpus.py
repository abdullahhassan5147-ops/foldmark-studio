"""Thin harness module: ocr_corpus. check(ctx)->{pass:True|False|None(SKIP),detail}"""

def check(ctx):
    home=ctx['work']/'ocr'; home.mkdir(exist_ok=True)
    fake=ctx['work']/'fake-tess.sh'
    fake.write_text('#!/bin/sh\nif [ "$1" = "--version" ]; then echo fake; exit 0; fi\ncase "$*" in *eng+urd*) echo "GARBAGEOUTPUT nonsense words filling twenty chars";; *) echo "CORRECTMARKER the real english text of the page";; esac\n')
    fake.chmod(0o755)
    img=ctx['work']/'x.png'; img.write_bytes(b'\\x89PNG\\r\\n\\x1a\\n'+b'0'*100)
    rc,out,err=ctx['run'](['convert',str(img),'--json'],home,env={'FOLDMARK_TESSERACT':str(fake),'FOLDMARK_OCR':'1'})
    return {'pass':'CORRECTMARKER' in out,'detail':f'O6 lang scoring rc={rc} correct={"CORRECTMARKER" in out}'}

