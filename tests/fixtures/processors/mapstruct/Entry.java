package model;

import org.mapstruct.factory.Mappers;

public class Entry {
    public static void main(String[] args) {
        Location home = new Location();
        home.setTown("Hangzhou");
        Person person = new Person();
        person.setName("Ada");
        person.setAddress(home);
        ProfileMapper mapper = Mappers.getMapper(ProfileMapper.class);
        View item = mapper.view(person);
        System.out.println(item.getNickname() + ":" + item.getCity() + ":" + item.getNote());
    }
}
