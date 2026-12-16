package model;

public class Entry {
    public static void main(String[] args) {
        Profile profile = new Profile().name("Ada").active(true);
        Account account = new Account().setOpen(profile.active()).setCode("123");
        Badge badge = Badge.builder().label(profile.name()).active(account.isOpen()).build();
        Badge copy = badge.toBuilder().label("Grace").build();
        System.out.println(badge.getLabel() + ":" + copy.withLabel("Lin").getLabel()
                + ":" + account.isOpen() + ":" + account.getCode());
    }
}
