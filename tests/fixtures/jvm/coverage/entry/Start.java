package entry;

import helpers.Helper;

public final class Start {
    public static void main(String[] args) {
        System.out.println(new Helper().twice(Local.value()));
    }
}
