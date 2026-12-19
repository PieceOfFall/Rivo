package api;
public @interface Headers {
    Choice key();
    Choice[] keys();
    Class<? extends Failure> type();
    Choice CONST = Choice.VALUE;
}
enum Choice { VALUE }
