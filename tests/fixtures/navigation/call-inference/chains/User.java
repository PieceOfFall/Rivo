package check;
import check.Chains.*;
import check.Chains.Alpha;
import check.Chains.Beta;
import check.Chains.Gamma;
import check.Chains.Delta;
import check.Chains.Direct;
import static check.Chains.Alpha.begin;
public class User {
  String alpha(String s) {return Alpha.<String>begin().supply(s).result();}
  String beta(String s) {return Beta.<String>begin().supply(s).result();}
  String gamma(String s) {return Gamma.<String>begin().supply(s).result();}
  String delta(String s) {return Delta.<String>begin().supply(s).result();}
  String direct(String s) {return Direct.<String>begin().supply(s).result();}
  String simple(String s) {return new Alpha.Branch<String>().supply(s).result();}
  String local(String s) {Alpha.Branch<String> a=Alpha.begin();return a.supply(s).result();}
  String typed(String s) {var a=Alpha.<String>begin();return a.supply(s).result();}
  Object infer(String s) {return Alpha.begin().supply(s).result();}
  Object stat(String s) {return begin().supply(s).result();}
  Object qualified(String s) {return check.Chains.Alpha.<String>begin().supply(s).result();}
  Object outer(String s) {return Chains.Alpha.<String>begin().supply(s).result();}
  Object broken(String s) {return Alpha.<String>begin().supply(s).supply(s).result();}
  String parent(String s, Chains.Root.Stage<String,?> a) {return a.supply(s).result();}
}
