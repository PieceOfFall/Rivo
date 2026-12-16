package sample;

import java.util.*;
import java.util.function.*;
import java.util.stream.Collectors;

class Message {
    final String value;
    Message() { this("blank"); }
    Message(String value) { this.value = value; }
    String text() { return value; }
    String text(String suffix) { return value + suffix; }
    String text(int suffix) { return value + (suffix * 2); }
    static Message create(String value) { return new Message(value); }
    static Message create(int value) { return new Message("N" + value); }
    boolean present() { return !value.isEmpty(); }
}

public class Entry {
    static String run(List<Message> messages) {
        Message first = messages.get(0);
        Supplier<String> read = first::text;
        Function<String, String> tag = first::text;
        IntFunction<String> multiply = first::text;
        Function<Message, String> unbound = Message::text;
        BiFunction<Message,String,String> join = Message::text;
        BiFunction<Message,Integer,String> number = Message::text;
        Function<String, Message> factory = Message::create;
        IntFunction<Message> numeric = Message::create;
        String labels = messages.stream().filter(Message::present)
                .map(Message::text).collect(Collectors.joining(","));
        String roundtrip = messages.stream().map(Message::text)
                .map(Message::new).filter(x -> x.present())
                .map(v -> v.text()).collect(Collectors.joining());
        return read.get() + tag.apply("!") + multiply.apply(2)
                + unbound.apply(first) + join.apply(first, "~") + number.apply(first, 3)
                + factory.apply("T").text() + numeric.apply(9).text()
                + labels + "/" + roundtrip;
    }

    public static void main(String[] args) {
        System.out.print(run(Arrays.asList(new Message("A"), new Message("B"))));
    }
}
