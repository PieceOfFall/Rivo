package api;
public @interface Surface {
    Choice type();
    Choice[] values();
    Class<? extends Hidden> target();
    Choice CONST=Choice.A;
    enum Options {
        OPEN;
        protected static class Inner {}
        public Inner nested;
        protected Hidden value;
    }
    record Item(Choice key) {
        public Item(Choice key){this.key=key;}
        protected Hidden value(){return null;}
        public Choice key(){return key;}
    }
}
enum Choice { A }
class Hidden {}
