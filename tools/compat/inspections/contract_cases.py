"""Java 8 inspection probes for source annotations and method contracts."""
from functools import partial
from pathlib import Path

from . import null_cases

FIXTURE = Path(__file__).resolve().parents[3] / 'tests/fixtures/inspections/contracts'
LIBRARY = {str(p.relative_to(FIXTURE)): p.read_text(encoding='utf-8')
           for p in sorted(FIXTURE.rglob('*.java'))}


BODIES = {
    'Present': 'String s=args[0]; Guard.present(s); return s==null ? 0 : 1;',
    'PresentNull': 'String s=null; Guard.present(s); return s.length();',
    'PresentLiteral': 'Guard.present(null); return args.length;',
    'Missing': 'String s=args[0]; Guard.missing(s); return s.length();',
    'Test': 'String s=args[0]; Guard.test(s!=null, "s"); return s==null?0:1;',
    'State': 'String s=args[0]; Guard.state(s!=null, "s"); return s==null?0:1;',
    'NotFail': 'String s=args[0]; Guard.reject(s==null); return s.length();',
    'Reject': 'String s=args[0]; Guard.reject(s!=null); return s.length();',
    'Compound': 'String s=args[0]; Guard.state(s!=null && !s.isEmpty(), "needed"); return s.length();',
    'Exit': 'String s=args[0]; if(s==null) Guard.fail(); return s.length();',
    'ExitMsg': 'String s=args[0]; if(s==null) Guard.fail("missing"); return s.length();',
    'Empty': 'String s=args.length>1 ? null : args[0]; if(Guard.empty(s)) return 0; return s.length();',
    'SpringEmpty': 'String s=args.length>1 ? null : args[0]; if(Guard.isEmpty(s)) return 0; return s.length();',
    'OneWay': 'String s=args[0]; if(Guard.empty(s)) return s.length(); return 1;',
    'OneWayNegated': 'String s=args[0]; if(!Guard.hasText(s)) return s.length(); return 1;',
    'HasText': 'String s=args.length>1 ? null : args[0]; return Guard.hasText(s) ? s.length() : 0;',
    'IfAnd': 'String s=args.length>1 ? null : args[0]; if(Guard.hasText(s) && s.length()>1) return 2; return 0;',
    'Absent': 'String s=args[0]; if(Guard.absent(s)) return s.length(); return 0;',
    'Exists': 'String s=args[0]; if(Guard.exists(s)) return 0; return s.length();',
    'ExistsNot': 'String s=args[0]; if(!Guard.exists(s)) return s.length(); return 0;',
    'Propagate': 'String s=args[0]; String t=Guard.required(s); return t==null ? 0 : 1;',
    'PropagateInput': 'String s=args[0]; Guard.required(s); return s==null?0:1;',
    'ReturnNull': 'String s=null; return Guard.trim(s).length();',
    'ReturnNotNull': 'String s=Guard.trim("a"); return s==null ? 0 : 1;',
    'Always': 'String s=Guard.defaulted(args[0]); return s==null?0:1;',
    'Overloaded': 'String s=args[0]; Guard.check("s",s); return s==null?0:1;',
    'OverloadOther': 'String s=args[0]; Guard.check(s,1); return s==null?0:1;',
    'Either': 'String a=args[0]; String b=args[1]; Guard.either(a,b); if(a==null)return b.length(); return a.length();',
    'EitherNull': 'String s=args[0]; Guard.either(null,s); return s==null?0:1;',
    'Lookup': 'String s=Guard.find(args[0]); return s.length();',
    'InlineLookup': 'return Guard.find(args[0]).length();',
    'Get': 'String s=Guard.get(args[0]); return s==null?0:1;',
    'LookupCheck': 'String s=Guard.find(args[0]); if(s==null)return 0; return s.length();',
    'PresentMaybe': 'String s=Guard.find(args[0]); Guard.present(s); return s.length();',
    'UseNull': 'return Guard.use(null);',
    'UseMaybe': 'String s=Guard.find(args[0]); return Guard.use(s);',
    'UseUnknown': 'return Guard.use(args[0]);',
}


extend = partial(null_cases.extend, bodies=BODIES, library=LIBRARY)
cases = partial(null_cases.cases, bodies=BODIES, library=LIBRARY)
