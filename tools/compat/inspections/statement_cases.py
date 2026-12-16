"""Java 8 empty statements, switch ordering, loop exits and redundant jumps."""
from functools import partial

from . import null_cases

BODIES = {
    'IfEmptyComment': 'if(args.length==0){ /* keep */ }return args.length;',
    'IfEmptyLine': 'if(args.length==1){\n// keep\n}return args.length;',
    'IfSemi': 'if(args.length==0); return args.length;',
    'IfSemiBlock': 'if(args.length==1){;} return args.length;',
    'IfElseEmpty': 'if(args.length==2){}else{}return args.length;',
    'IfEmptyElse': 'if(args.length==0){}else return 1;return 0;',
    'IfElseSemi': 'if(args.length==0)return 0;else;return args.length;',
    'IfElseComment': 'if(args.length==0)return 0;else{ /* empty */ }return args.length;',
    'IfEmptySuppress': '//noinspection EmptyStatementBody\nif(args.length>1){}return 0;',
    'WhileSemi': 'while(args.length>0);return 0;',
    'WhileComment': 'while(args.length>1){ /* spin */ }return 1;',
    'WhileNever': 'while(true){}',
    'DoSemi': 'do ;while(args.length>1);return 1;',
    'DoEmpty': 'do{}while(args.length>0);return 0;',
    'DoComment': 'do{ /* check */ }while(args.length>1);return args.length;',
    'DoCondition': 'do{System.out.print(args.length);}while(false);return args.length;',
    'ForSemi': 'for(int i=0;i<args.length;i++);return args.length;',
    'ForEmpty': 'for(int i=0;i<args.length;i++){}return args.length;',
    'ForComment': 'for(int i=0;i<args.length;i++){ /* spin */ }return args.length;',
    'ForEach': 'for(String s:args){}return args.length;',
    'ForEachSemi': 'for(String s:args);return args.length;',
    'ForEachBreak': 'for(String s:args){System.out.print(s);break;}return args.length;',
    'ForEachThrow': 'for(String s:args){throw new Error(s);}return 0;',
    'ForEver': 'for(;;){}',
    'ForBreak': 'for(;;){break;}return args.length;',
    'NestedBreak': 'while(args.length>0){while(args.length>1){break;} if(args.length==1)break;}return 0;',
    'TryReturn': 'while(args.length==0){try{return 0;}finally{System.out.print(0);}}return 1;',
    'TryBreak': 'while(args.length==0){try{break;}finally{System.out.print(1);}}return args.length;',
    'SyncComment': 'synchronized(Statements.class){ /* guard */ }return args.length;',
    'SyncEmpty': 'synchronized(Statements.class){}return args.length+1;',
    'SyncSemi': 'synchronized(Statements.class){;}return args.length+2;',
    'SwitchComment': 'switch(args.length){ /* documentation */ }return args.length+3;',
    'SwitchDefaultEarly': 'switch(args.length){default: case 1:return 1;case 2:return 2;}',
    'SwitchDefaultMiddle': 'switch(args.length){case 2:return 2;default:return 0;case 1:return 1;}',
    'SwitchDefaultStack': 'switch(args.length){case 0:default:case 1:return 1;}',
    'SwitchDefaultFall': 'switch(args.length){default:args[0]="none";case 1:break;}return args.length;',
    'SwitchBreakLabel': 'here:switch(args.length){case 1:break here;default:break;}return args.length;',
    'ContinueLast': 'for(int i=0;i<args.length;i++){System.err.print(i);continue;}return 1;',
    'ContinueOnly': 'while(args.length==0){continue;}return args.length;',
    'ContinueIf': 'for(String s:args){if(s==null)continue;}return args.length;',
    'ContinueIfAfter': 'for(String s:args){if(s==null)continue; System.err.print(s);}return 0;',
    'ContinueOuter': 'outer:for(int i=0;i<args.length;i++){for(String s:args){if(s==null)continue outer;}}return 1;',
    'ContinueSame': 'here:while(args.length==1){continue here;}return 0;',
    'BreakSame': 'here:while(args.length==1){break here;}return args.length;',
    'BreakOuter': 'outer:while(args.length>0){for(String s:args)if(s==null)break outer;}return args.length;',
    'BreakBlock': 'here:{System.out.print(args.length);break here;}return 0;',
}

LIBRARY = {'nulls/Statements.java': 'package nulls;\npublic class Statements {}\n'}
extend = partial(null_cases.extend, bodies=BODIES, library=LIBRARY)
cases = partial(null_cases.cases, bodies=BODIES, library=LIBRARY)
