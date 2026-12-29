//! QA only. Capture the real application widgets and their textures offscreen.
#![allow(clippy::all)]
use super::*;
use std::{collections::HashMap,fs};
struct Render {
    ctx:Context,
    maps: HashMap<TextureId,ColorImage>
}
impl Render {
    fn frame(&mut self,app:&mut Desktop,events:Vec<Event>)->FullOutput{
        let mut input=RawInput{screen_rect:Some(box_at(0.,0.,1080.,720.)),focused:true,events,..Default::default()};
        input.viewports.get_mut(&ViewportId::ROOT).unwrap().native_pixels_per_point=Some(1.75);
        let mut out=self.ctx.run(input,|ctx|app.draw(ctx));
        for (id,d) in out.textures_delta.set.drain(..){
            let epaint::ImageData::Color(img)=d.image;
            if let Some([x,y])=d.pos {
                let to=self.maps.get_mut(&id).unwrap();
                for j in 0..img.height(){
                    let s=(j+y)*to.width()+x;
                    let a=j*img.width();
                    to.pixels[s..s+img.width()].copy_from_slice(&img.pixels[a..a+img.width()]);
                }
            }else{self.maps.insert(id,(*img).clone());}
        }
        out
    }
    fn render(&mut self,app:&mut Desktop,name:&str,modal:bool){
        for _ in 0..8{
            self.frame(app,vec![Event::PointerGone]);
            thread::sleep(Duration::from_millis(35));
        }
        let out=self.frame(app,vec![]);
        let scale=out.pixels_per_point;
        let mut area=box_at(0.,0.,1080.,720.);
        if modal {
            for item in &out.shapes{
                if let Shape::Rect(shape)=&item.shape && shape.fill==Palette::new(app.dark,app.prefs.accent).panel &&
                    (470.0..660.0).contains(&shape.rect.width()) && shape.rect.height()>130. && shape.rect.center().distance(area.center())<60. {
                    area=shape.rect.expand(12.);break;
                }
            }
        }
        let [w,h]=[(area.width()*scale).round() as u32,(area.height()*scale).round() as u32];
        let origin=area.min.to_vec2()*scale;
        let mut buf=image::RgbImage::new(w,h);
        let point=|p:Pos2|p*scale-origin;
        for op in self.ctx.tessellate(out.shapes,scale) {
            let epaint::Primitive::Mesh(mesh)=op.primitive else{continue};
            let clip=Rect::from_min_max(point(op.clip_rect.min),point(op.clip_rect.max)).intersect(box_at(0.,0.,w as f32,h as f32));
            let img=&self.maps[&mesh.texture_id];
            let dim=vec2(img.width() as f32,img.height() as f32);
            for tri in mesh.indices.chunks_exact(3){
                let [a,b,c]=[tri[0],tri[1],tri[2]].map(|i|mesh.vertices[i as usize]);
                let [p,q,r]=[a,b,c].map(|x|point(x.pos));
                let bounds=Rect::from_min_max(p.min(q).min(r),p.max(q).max(r)).intersect(clip);
                let cross=|a:Vec2,b:Vec2|a.x*b.y-a.y*b.x;
                let det=cross(q-p,r-p);
                if det.abs()<0.00001{continue}
                for y in bounds.top().round() as u32..bounds.bottom().round() as u32{
                    for x in bounds.left().round() as u32..bounds.right().round() as u32{
                        let at=pos2(x as f32+0.5,y as f32+0.5)-p;
                        let v=cross(at,r-p)/det;
                        let z=cross(q-p,at)/det;
                        let u=1.-v-z;
                        if u< -0.00001 || v< -0.00001 || z< -0.00001{continue}
                        let xy=(a.uv.to_vec2()*u+b.uv.to_vec2()*v+c.uv.to_vec2()*z)*dim-Vec2::splat(0.5);
                        let pixel=|i:usize,j:usize|img[(i.min(img.width()-1),j.min(img.height()-1))];
                        let i=xy.x.max(0.) as usize;
                        let j=xy.y.max(0.) as usize;
                        let (fx,fy)=(xy.x.max(0.).fract(),xy.y.max(0.).fract());
                        let color=|k:usize|{
                            let tex=(pixel(i,j)[k] as f32*(1.-fx)+pixel(i+1,j)[k] as f32*fx)*(1.-fy)+(pixel(i,j+1)[k] as f32*(1.-fx)+pixel(i+1,j+1)[k] as f32*fx)*fy;
                            (a.color[k] as f32*u+b.color[k] as f32*v+c.color[k] as f32*z)*tex/255.
                        };
                        let dst=buf.get_pixel_mut(x,y);
                        let left=1.-color(3)/255.;
                        for k in 0..3{dst[k]=(dst[k] as f32*left+color(k)).round() as u8;}
                    }
                }
            }
        }
        println!("Captured {name} at {w} × {h}");
        buf.save(format!("captures/{name}.webp")).unwrap();
    }
    fn click(&mut self,app:&mut Desktop,needle:&str){
        let out=self.frame(app,vec![]);
        let mut pos=out.shapes.iter().rev().find_map(|item|{
            if let Shape::Text(t)=&item.shape && t.galley.text().trim().starts_with(needle){return Some(t.pos+t.galley.size()*0.5)}None
        }).unwrap_or_else(||panic!("Missing {needle}"));
        if needle=="Timestamp" {pos.x+=324.;}
        self.frame(app,vec![Event::PointerMoved(pos)]);
        for pressed in [true,false]{
            self.frame(app,vec![Event::PointerMoved(pos),Event::PointerButton{pos,button:PointerButton::Primary,pressed,modifiers:Default::default()}]);
        }
        self.frame(app,vec![Event::PointerGone]);
    }
    fn wait(&mut self,app:&mut Desktop,condition:impl Fn(&Desktop)->bool){
        for _ in 0..1800 {
            self.frame(app,vec![]);
            if condition(app){return}
            thread::sleep(Duration::from_millis(40));
        }
        panic!("Timeout: {}",app.status);
    }
}
#[test]
fn capture_windows()->anyhow::Result<()>{
    if std::env::var("RILE_CAPTURE").as_deref()!=Ok("yes") {return Ok(())}
    fs::create_dir_all("captures")?;
    let dir=PathBuf::from(r"C:\Rile Samples");
    fs::create_dir(&dir)?;
    let movie=dir.join("Rile tour.mp4");
    fs::copy("assets/demo/rile-demo.mp4",&movie)?;
    let mut r=Render{ctx:Context::default(),maps:Default::default()};
    configure(&r.ctx);
    let mut app=Desktop::new(vec![movie.clone()],Engines::discover());
    app.dark=true;
    app.prefs.check_updates=false;
    app.select("jpg");
    app.start();
    r.wait(&mut app,|a|a.modal==Some(Dialog::Required));
    r.render(&mut app,"on-demand",true);
    r.click(&mut app,"Download & convert");
    r.wait(&mut app,|a|a.modal==Some(Dialog::Frames));
    for _ in 0..18 {r.frame(&mut app,vec![]);thread::sleep(Duration::from_millis(60));}
    r.click(&mut app,"Timestamp");
    for _ in 0..18 {r.frame(&mut app,vec![]);thread::sleep(Duration::from_millis(60));}
    r.render(&mut app,"single",true);
    r.click(&mut app,"Every N seconds");
    r.render(&mut app,"frames",true);
    r.click(&mut app,"Extract frames");
    r.wait(&mut app,|a|!a.busy());
    assert!(!app.error,"{}",app.status);
    println!("Frames {:?}",app.history);
    r.render(&mut app,"wheel",false);
    let png=dir.join("Home screen.png");
    fs::copy("assets/home.png",&png)?;
    let txt=dir.join("Release notes.txt");
    fs::write(&txt,"Rile\nRelease notes\nFrame extraction and file management")?;
    for (src,target) in [(png,"webp"),(txt,"pdf")]{
        let settings=Settings{target:target.to_owned(),track_outputs:true,..Default::default()};
        let job=batch::run(&[src],&settings,&app.engines,|_,_|{})?.remove(0);
        assert!(!job.failed());
        app.history.insert(0,job);
    }
    app.queue.clear();app.home=true;app.status.clear();
    for _ in 0..16 {r.frame(&mut app,vec![]);thread::sleep(Duration::from_millis(55));}
    r.render(&mut app,"home",false);
    app.modal=Some(Dialog::Engines);
    r.render(&mut app,"engines",true);
    app.modal=Some(Dialog::History);
    for job in app.history.iter().take(2){
        app.files.selected.insert((job.outputs[0].clone(),job.receipts[0].clone().unwrap()));
    }
    r.render(&mut app,"history",true);
    r.click(&mut app,"Delete selected");
    assert!(app.modal==Some(Dialog::Delete));
    r.render(&mut app,"confirm",true);
    r.click(&mut app,"Move to Recycle Bin");
    r.wait(&mut app,|a|!a.files.busy());
    println!("Recycle result {:?}",app.status);
    assert!(app.history.len()==1);
    assert!(movie.exists() && dir.join("Release notes.txt").exists() && dir.join("Home screen.png").exists());
    Ok(())
}
