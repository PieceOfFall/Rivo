package check;
public class Cases {
    public boolean no(Object x){return x instanceof String ignore;}
    public boolean other(Object x){return x instanceof String ignored0;}
    public boolean lower(Object x){return x instanceof String ignoreCase;}
    public boolean upper(Object x){return x instanceof String Ignored;}
    public boolean underscore(Object x){return x instanceof String ignored_; }
    @SuppressWarnings("unused") public boolean suppressed(Object x){return x instanceof String word;}
    public boolean uses(Object x){return x instanceof String word && word != null;}
    public boolean read(Object x){if(x instanceof String word)word.trim();return false;}
    public boolean stores(Object x){if(x instanceof String word){word="";}return false;}
    public boolean assign(Object x){if(x instanceof String word){word="";return word.isEmpty();}return false;}
    public boolean sometimes(Object x, boolean b){if(x instanceof String word){if(b)word="";return word.isEmpty();}return false;}
    public boolean unused(Object x){return x instanceof String word; }
}
