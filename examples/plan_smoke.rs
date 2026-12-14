use serde_json::{Value,json};
use shinian::{library::Settings,*};
use std::io::{stdin,BufRead};
fn main(){
 let cfg=Settings::default().select(std::env::temp_dir().join(uuid()),"create").unwrap();
 let mut db=cfg.open().unwrap();
 for line in stdin().lock().lines(){
 let msg:Value=serde_json::from_str(&line.unwrap()).unwrap();
 let v=&msg["data"];
 let result=(||->Result<Value>{match msg["op"].as_str().unwrap(){
 "info"=>Ok(json!({"config":cfg,"ready":true,"failed":[]})),
 "dueToday"=>{db.execute("UPDATE item SET body=json_set(body,'$.next_review',date('now','localtime')) WHERE body->>'$.next_review' IS NOT NULL",[]).unwrap();Ok(Value::Null)},
 "create"=>capture(&mut db,"manual",v.clone()),
 "change"=>change(&db,v).map(|_|Value::Null),
 "get"=>get(&db,v["id"].as_str().unwrap(),v["trash"]==true),
 "list"=>list(&db,v["view"].as_str().unwrap(),&v["params"]),
 "expire"=>{db.execute("UPDATE reminder SET due='2000-01-01T00:00:00Z'",[]).unwrap(); Ok(json!(organize::scan(&db,&cfg)?.total))},
 "watch"|"latest"=>Ok(Value::Null),
 op=>organize::run(&db,op,v)
 }})();
 println!("{}",serde_json::to_string(&result).unwrap());
 }
}
