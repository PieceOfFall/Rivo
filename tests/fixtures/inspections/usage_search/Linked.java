package tester;
public class Linked {
    public void exact(String s) {System.out.print(s);}
    public void wrong(String s) {System.out.print(s);}
    public void generic(java.util.List<String> names) {System.out.print(names);}
    public void raw(java.util.List<Integer> nums) {System.out.print(nums);}
    public void typed(java.util.List<Boolean> flags) {System.out.print(flags);}
    public void renamed(java.util.List<String> names) {System.out.print(names);}
    public <T> void variable(T key) {System.out.print(key);}
    public <U extends Number> void bounded(U what) {System.out.print(what);}
    public void multiline(String a, int b) {System.out.print(a+b);}
    public void bare(int x) {System.out.print(x);}
    public void noargs() {}
    public void noargs(int x) {System.out.print(x);}
    public void inaccessible(int k) {System.out.print(k);}
    private void hush() {}
    public void wrongOwner() {}
    public void plainSee() {}
    public void plainSeeLabel() {}
    public void plainSeeQuoted() {}
    public void codeLike() {}
    public void codeNested() {}
}
